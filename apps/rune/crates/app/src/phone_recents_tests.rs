use client::ws::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};

const PHONE: (f32, f32) = (390.0, 844.0);
const DAY: f64 = 86_400_000.0;

/// Alpha on a phone with `chats` (id, project, created at) and `activity` as the
/// `chat_activity` watch state.
fn seeded(chats: &[(&str, Option<&str>, f64)], activity: Value) -> State {
    let mut s = showing_alpha();
    let list: Vec<Value> = chats
        .iter()
        .map(|(id, project, created)| {
            let mut row = json!({ "sessionId": id, "projectId": project, "title": format!("Title {id}"), "createdAt": created, "lastActivityAt": created });
            // A quick chat as the host stores it: the unassigned sentinel and `kind: "quick"`.
            if project.is_none() {
                row["projectId"] = json!("__unassigned__");
                row["kind"] = json!("quick");
            }
            row
        })
        .collect();
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!(list))),
    });
    // Alpha's workspace record and terminal layout: none saved.
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.apply(Output::WatchState {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        state: json!({ "sessions": activity }),
    });
    s
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    element(rt, key).label.unwrap_or_default()
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn calls(rt: &Runtime<State>, kind: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                call,
                kind: k,
                payload,
                ..
            } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn needs_you(project: &str) -> Value {
    json!({ "busy": false, "needsYou": true, "unread": false, "turnEnd": null, "projectId": project })
}

fn open_drawer(rt: &mut Runtime<State>) {
    tap(rt, "phone-menu");
    assert!(present(rt, crate::DRAWER));
}

#[test]
fn the_header_shows_how_many_other_chats_need_you() {
    let s = seeded(
        &[
            ("c1", Some("p-a"), 1.0),
            ("c2", Some("p-a"), 2.0),
            ("c3", Some("p-b"), 3.0),
        ],
        json!({ "c1": needs_you("p-a"), "c2": needs_you("p-a"), "c3": needs_you("p-b") }),
    );
    let mut rt = runtime_with(s, PHONE);
    assert_eq!(
        label(&rt, "phone-attention"),
        "2 other chats need you",
        "beta's request is not alpha's"
    );
    assert_eq!(label(&rt, "phone-menu"), "Open menu");
    assert!(!present(&rt, "phone-menu-dot"));
    tap(&mut rt, "phone-attention");
    assert!(present(&rt, crate::DRAWER), "the pill opens the drawer");
}

#[test]
fn the_header_is_52_points_and_titles_the_launcher_new_chat() {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    let rt = runtime_with(s, PHONE);
    assert_eq!(element(&rt, "phone-header").rect[3], 52.0);
    assert_eq!(texts(&rt)[0], "New chat");
    for key in ["phone-menu", "phone-new-chat", "phone-more-button"] {
        let r = element(&rt, key).rect;
        assert!(r[2] >= 44.0 && r[3] >= 44.0, "{key} is a touch target: {r:?}");
    }
    s = rt.state;
    s.open_chat("c1");
    let mut rt = runtime_with(s, PHONE);
    assert_eq!(texts(&rt)[0], "Title c1");
    tap(&mut rt, "phone-new-chat");
    assert_eq!(texts(&rt)[0], "New chat", "the launcher over a chat");
}

#[test]
fn the_chat_on_screen_is_not_counted() {
    let mut s = seeded(
        &[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)],
        json!({ "c1": needs_you("p-a"), "c2": needs_you("p-a") }),
    );
    s.open_chat("c1");
    let rt = runtime_with(s, PHONE);
    assert_eq!(label(&rt, "phone-attention"), "1 other chat needs you");
}

#[test]
fn an_open_chat_that_cannot_resume_counts_without_a_host_request() {
    let mut s = seeded(
        &[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)],
        json!({}),
    );
    s.open_chat("c2");
    let session = json!({
        "id": "c2", "agentId": "a1", "status": "closed", "title": "Title c2", "activeTurn": false,
        "openTurnId": null, "projectId": "p-a", "lastError": "Resume failed: agent exited"
    });
    s.session.chat.acp.sessions.insert(
        "c2".into(),
        serde_json::from_value(session).expect("a session"),
    );
    s.open_chat("c1");
    let rt = runtime_with(s, PHONE);
    assert_eq!(
        label(&rt, "phone-attention"),
        "1 other chat needs you",
        "c2's local session cannot resume by itself"
    );
}

#[test]
fn a_parked_projects_open_chat_still_counts_for_that_project() {
    let mut s = seeded(
        &[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)],
        json!({}),
    );
    s.open_chat("c2");
    let session = json!({
        "id": "c2", "agentId": "a1", "status": "closed", "title": "Title c2", "activeTurn": false,
        "openTurnId": null, "projectId": "p-a", "lastError": "Resume failed: agent exited"
    });
    s.session.chat.acp.sessions.insert(
        "c2".into(),
        serde_json::from_value(session).expect("a session"),
    );
    // Alpha's tree parks (another project shows); the tree on screen no longer has c2.
    let parked = s.session.workspace.store.tree.clone();
    s.session.workspace.store.parked_trees.insert("p-a".into(), parked);
    s.session.workspace.store.active_project_id = "p-b".into();
    let tab = crate::phone_recents::open_chat_tabs(&s)
        .into_iter()
        .find(|(_, id)| id == "c2")
        .expect("c2's tab")
        .0;
    s.session.workspace.step(model::workspace::Event::RemoveTab(tab));
    assert!(
        crate::phone_recents::open_chat_tabs(&s)
            .iter()
            .all(|(_, id)| id != "c2")
    );
    assert_eq!(
        s.needs_you_chats().get("c2").map(String::as_str),
        Some("p-a")
    );
}

#[test]
fn a_chat_not_open_here_needs_the_host_request() {
    let mut s = seeded(
        &[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)],
        json!({}),
    );
    let session = json!({
        "id": "c2", "agentId": "a1", "status": "closed", "title": "Title c2", "activeTurn": false,
        "openTurnId": null, "projectId": "p-a", "lastError": "Resume failed: agent exited"
    });
    s.session.chat.acp.sessions.insert(
        "c2".into(),
        serde_json::from_value(session).expect("a session"),
    );
    s.open_chat("c1");
    let rt = runtime_with(s, PHONE);
    assert!(
        !present(&rt, "phone-attention"),
        "React reads the local session of an open chat only"
    );
}

#[test]
fn host_quick_chats_list_under_quick_chats_newest_created_first() {
    // q-old was created first but has the newest activity: Recents keeps creation order.
    let mut s = seeded(
        &[
            ("q-old", None, 1.0),
            ("q-new", None, 2.0),
            ("c1", Some("p-a"), 3.0),
        ],
        json!({}),
    );
    let mut list = s.session.chats.list().to_vec();
    list.iter_mut()
        .find(|c| c.session_id == "q-old")
        .unwrap()
        .last_activity_at = 99.0;
    s.session.chats.replace(list);
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    let keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("recent-q"))
        .collect();
    assert_eq!(keys, ["recent-q-new", "recent-q-old"]);
}

#[test]
fn no_pill_without_requests() {
    let rt = runtime_with(seeded(&[("c1", Some("p-a"), 1.0)], json!({})), PHONE);
    assert!(!present(&rt, "phone-attention"));
    assert_eq!(label(&rt, "phone-menu"), "Open menu");
}

#[test]
fn a_narrow_phone_folds_the_pill_into_a_dot_on_the_menu() {
    let s = seeded(
        &[("c1", Some("p-a"), 1.0)],
        json!({ "c1": needs_you("p-a") }),
    );
    let rt = runtime_with(s, (340.0, 700.0));
    assert!(!present(&rt, "phone-attention"));
    assert!(present(&rt, "phone-menu-dot"));
    assert_eq!(label(&rt, "phone-menu"), "Open menu, 1 chat needs you");
}

#[test]
fn the_drawer_project_row_follows_git_and_never_invents_main() {
    let s = seeded(&[], json!({}));
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    assert!(
        !present(&rt, "drawer-project-detail"),
        "a project not known to be git shows its name only"
    );
    assert!(!texts(&rt).iter().any(|t| t.contains("main · Local")));

    rt.update_if(|s, _| {
        let alpha = s
            .session.projects
            .store
            .projects
            .iter_mut()
            .find(|p| p.id == "p-a")
            .unwrap();
        alpha.client.is_git_repo = Some(true);
        alpha.client.git_branch = Some("dev".into());
        true
    });
    rt.frame(0.1);
    assert_eq!(
        element(&rt, "drawer-project-detail").text.as_deref(),
        Some("dev · Local")
    );
    rt.update_if(|s, _| {
        s.session.projects
            .store
            .projects
            .iter_mut()
            .find(|p| p.id == "p-a")
            .unwrap()
            .client
            .git_branch = None;
        true
    });
    rt.frame(0.2);
    assert_eq!(
        element(&rt, "drawer-project-detail").text.as_deref(),
        Some("Detached HEAD · Local")
    );
}

#[test]
fn the_header_subtitle_names_the_branch_only_when_there_is_one() {
    let mut s = seeded(&[], json!({}));
    let alpha = s
        .session.projects
        .store
        .projects
        .iter_mut()
        .find(|p| p.id == "p-a")
        .unwrap();
    alpha.client.is_git_repo = Some(true);
    alpha.client.git_branch = Some("dev".into());
    let rt = runtime_with(s, PHONE);
    assert_eq!(
        label(&rt, "phone-project-line"),
        "alpha · dev, switch project"
    );
    let rt = runtime_with(seeded(&[], json!({})), PHONE);
    assert_eq!(
        label(&rt, "phone-project-line"),
        "alpha, switch project",
        "no made-up main"
    );
}

#[test]
fn recents_group_open_chats_first_then_by_creation_day() {
    let now = crate::ids::now_ms();
    let today = crate::ids::day_start(now);
    let chats = [
        ("today", Some("p-a"), today + 1.0),
        ("yesterday", Some("p-a"), today - 1000.0),
        ("earlier", Some("p-a"), today - 5.0 * DAY),
        ("open", Some("p-a"), today - 9.0 * DAY),
    ];
    let mut s = seeded(&chats, json!({}));
    s.open_chat("open");
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    let order: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| {
            k.starts_with("recents-group-") || (k.starts_with("recent-") && k != "recent-status")
        })
        .collect();
    assert_eq!(
        order,
        [
            "recents-group-active",
            "recent-open",
            "recents-group-today",
            "recent-today",
            "recents-group-yesterday",
            "recent-yesterday",
            "recents-group-earlier",
            "recent-earlier"
        ]
    );
    let shown = texts(&rt);
    let yesterday_clock = format!("Yesterday {}", crate::ids::clock_time(today - 1000.0));
    assert!(
        shown.contains(&yesterday_clock),
        "a row shows when it was created: {shown:?}"
    );
    assert!(shown.contains(&crate::ids::clock_time(today + 1.0)));
}

#[test]
fn an_open_chat_closes_from_its_recents_actions() {
    let mut s = seeded(
        &[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)],
        json!({}),
    );
    s.open_chat("c1");
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    assert_eq!(super::open_chat_tabs(&rt.state).len(), 1);
    rt.update_if(|s, _| {
        s.phone.chat = Some("c2".into());
        s.overlays.open(crate::phone::RECENTS);
        true
    });
    rt.frame(0.1);
    assert!(
        !present(&rt, "recents-close"),
        "a chat with no tab has nothing to close"
    );
    assert!(
        present(&rt, "recents-rename"),
        "a project chat can be renamed"
    );
    rt.state.close(crate::phone::RECENTS);
    rt.update_if(|s, _| {
        s.phone.chat = Some("c1".into());
        s.overlays.open(crate::phone::RECENTS);
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "recents-close");
    assert!(
        super::open_chat_tabs(&rt.state).is_empty(),
        "the chat's tab closed"
    );
    assert!(!rt.state.overlays.is_open(crate::phone::RECENTS));
}

fn typed(rt: &mut Runtime<State>, words: &str) {
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::default(),
    });
    for ch in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
}

#[test]
fn a_quick_chat_renames_from_its_recents_actions_and_rolls_back_on_refusal() {
    let s = seeded(&[("q1", None, 1.0)], json!({}));
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    rt.update_if(|s, _| {
        s.phone.chat = Some("q1".into());
        s.overlays.open(crate::phone::RECENTS);
        true
    });
    rt.frame(0.1);
    tap(&mut rt, "recents-rename");
    assert!(present(&rt, super::RENAME_FIELD));
    assert_eq!(label(&rt, super::RENAME_FIELD), "Rename Title q1");
    typed(&mut rt, "Plans");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.2);
    assert_eq!(
        rt.state.session.chats.get("q1").map(|c| c.title.as_str()),
        Some("Plans"),
        "the new title shows at once"
    );
    assert!(
        !rt.state.overlays.is_open(crate::phone::RECENTS),
        "Return closes the sheet"
    );
    let sent = calls(&rt, WsRequestType::RenameSession);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({ "sessionId": "q1", "title": "Plans" }));
    rt.update_if(|s, _| {
        s.apply(Output::Reply {
            call: sent[0].0,
            result: Err(WsError {
                code: "NOT_FOUND".into(),
                message: "persisted session not found".into(),
                details: None,
            }),
        });
        true
    });
    assert_eq!(
        rt.state.session.chats.get("q1").map(|c| c.title.as_str()),
        Some("Title q1"),
        "a refusal puts the stored title back"
    );
}

#[test]
fn escape_and_blank_titles_rename_nothing() {
    let s = seeded(&[("q1", None, 1.0)], json!({}));
    let mut rt = runtime_with(s, PHONE);
    rt.update_if(|s, _| {
        s.phone.chat = Some("q1".into());
        s.overlays.open(crate::phone::RECENTS);
        true
    });
    rt.frame(0.1);
    tap(&mut rt, "recents-rename");
    typed(&mut rt, "Nope");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.2);
    assert!(!present(&rt, super::RENAME_FIELD));
    assert!(rt.state.phone.chat_rename.is_none());
    assert!(!rt.state.rename_chat("q1", "   ", "Title q1", "Title q1"));
    assert!(
        !rt.state.rename_chat("q1", "\u{feff}", "Title q1", "Title q1"),
        "String.trim strips U+FEFF, so this title is blank"
    );
    assert!(!rt.state.rename_chat("q1", "Title q1", "Title q1", "Title q1"));
    assert!(calls(&rt, WsRequestType::RenameSession).is_empty());
}

#[test]
fn the_title_the_host_stored_replaces_the_typed_one() {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    let long = "x".repeat(200);
    assert!(s.rename_chat("c1", &long, "Title c1", "Title c1"));
    s.chat_renamed("c1", s.phone.rename_seq, &long, Ok(Some("x".repeat(120))));
    assert_eq!(s.session.chats.get("c1").map(|c| c.title.chars().count()), Some(120));
}

#[test]
fn an_edit_left_as_the_shown_title_renames_nothing_and_a_refusal_restores_the_stored_one() {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    // A folded row shows its root's "Plans" while this session stores "Title c1".
    assert!(!s.rename_chat("c1", "Plans", "Title c1", "Plans"));
    assert!(s.rename_chat("c1", "New", "Title c1", "Plans"));
    s.chat_renamed("c1", s.phone.rename_seq, "New", Err("refused".into()));
    assert_eq!(s.session.chats.get("c1").map(|c| c.title.as_str()), Some("Title c1"));
}

#[test]
fn a_refused_rename_puts_back_the_title_source_it_replaced() {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    if let Some(chat) = s.session.chats.list_mut().iter_mut().find(|c| c.session_id == "c1") {
        chat.title_source = Some("derived_first_message".into());
    }
    assert!(s.rename_chat("c1", "Untitled Chat 9", "Title c1", "Title c1"));
    assert!(s.session.chats.get("c1").is_some_and(model::chats::Chat::is_local_alias), "pending: the user's own title");
    s.chat_renamed("c1", s.phone.rename_seq, "Untitled Chat 9", Err("refused".into()));
    let chat = s.session.chats.get("c1").expect("the chat");
    assert_eq!(chat.title, "Title c1");
    assert_eq!(chat.title_source.as_deref(), Some("derived_first_message"), "the source it had, not none");
}

#[test]
fn an_older_failed_rename_never_undoes_a_newer_one() {
    let mut s = seeded(&[("q1", None, 1.0)], json!({}));
    assert!(s.rename_chat("q1", "One", "Title q1", "Title q1"));
    assert!(s.rename_chat("q1", "Two", "One", "One"));
    s.chat_renamed("q1", 1, "One", Err("refused".into()));
    assert_eq!(s.session.chats.get("q1").map(|c| c.title.as_str()), Some("Two"));
    s.chat_renamed("q1", 2, "Two", Err("refused".into()));
    assert_eq!(
        s.session.chats.get("q1").map(|c| c.title.as_str()),
        Some("Title q1"),
        "back to what the host stored"
    );
}

#[test]
fn an_older_stored_rename_is_what_a_newer_refusal_goes_back_to() {
    let mut s = seeded(&[("q1", None, 1.0)], json!({}));
    assert!(s.rename_chat("q1", "One", "Title q1", "Title q1"));
    assert!(s.rename_chat("q1", "Two", "One", "One"));
    s.chat_renamed("q1", 1, "One", Ok(None));
    s.chat_renamed("q1", 2, "Two", Err("refused".into()));
    assert_eq!(
        s.session.chats.get("q1").map(|c| c.title.as_str()),
        Some("One"),
        "the host stored One"
    );
}

#[test]
fn an_open_chat_row_leaves_another_pane_fullscreen() {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    s.show_chat("c1");
    let chat_pane = s.session.workspace.tree().active_pane_id.clone();
    // Another pane fullscreen (the tree check for its leaf is not what this tests).
    s.session.workspace.store.tree.fullscreen_pane_id = Some("elsewhere".into());
    let row = s.session.chats.get("c1").unwrap().clone();
    s.recents_open(&row, true);
    assert!(s.session.chat.opens.is_waiting_for("c1"), "a press on a list row is timed");
    assert_ne!(
        s.session.workspace.tree().fullscreen_pane_id.as_deref(),
        Some("elsewhere")
    );
    assert_eq!(s.session.workspace.tree().active_pane_id, chat_pane);
}

#[test]
fn more_offers_close_chat_over_a_chat_and_close_tab_over_other_tabs() {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "phone-more-button");
    assert!(
        !present(&rt, "more-close-chat"),
        "nothing to close on an empty workspace"
    );
    assert!(!present(&rt, "more-close-tab"));
    rt.state.close(crate::phone::MORE);

    rt.update_if(|s, _| {
        s.open_chat("c1");
        true
    });
    rt.frame(0.1);
    tap(&mut rt, "phone-more-button");
    rt.frame(1.0);
    rt.frame(2.0);
    tap(&mut rt, "more-close-chat");
    assert!(
        super::open_chat_tabs(&rt.state).is_empty(),
        "Close chat closed the chat tab"
    );
    assert!(!rt.state.overlays.is_open(crate::phone::MORE));

    rt.update_if(|s, _| {
        s.session.workspace
            .step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
        true
    });
    rt.frame(2.5);
    tap(&mut rt, "phone-more-button");
    rt.frame(3.5);
    rt.frame(4.5);
    assert!(!present(&rt, "more-close-chat"));
    tap(&mut rt, "more-close-tab");
    let tabs: usize = model::workspace::leaves(rt.state.session.workspace.root())
        .iter()
        .map(|l| l.tabs.len())
        .sum();
    assert_eq!(tabs, 0, "Close tab closed the Git tab");
}

#[test]
fn the_chats_tab_carries_the_attention_badge_and_empty_copy() {
    let s = seeded(
        &[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)],
        json!({ "c1": needs_you("p-a"), "c2": needs_you("p-a") }),
    );
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    assert_eq!(label(&rt, "drawer-tab-chats"), "Chats, 2 need you");
    assert!(present(&rt, "drawer-attention-badge"));
    let empty = seeded(&[], json!({}));
    let mut rt = runtime_with(empty, PHONE);
    open_drawer(&mut rt);
    assert_eq!(label(&rt, "drawer-tab-chats"), "Chats");
    assert!(texts(&rt).iter().any(|t| t.contains("No chats yet")));
    assert!(
        present(&rt, "drawer-new-quick"),
        "an empty list still offers New quick chat"
    );
}

#[test]
fn a_search_can_be_cleared_and_says_when_nothing_matches() {
    let s = seeded(&[("c1", Some("p-a"), 1.0)], json!({}));
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    rt.update_if(|s, _| {
        s.phone.query = rune::TextEdit::new("zzzz");
        true
    });
    rt.frame(0.016);
    assert!(
        texts(&rt)
            .iter()
            .any(|t| t.contains("No chats match this search."))
    );
    assert!(
        !present(&rt, "drawer-new-quick"),
        "a search that matches nothing hides Quick chats, as React does"
    );
    assert!(present(&rt, "drawer-clear-search"));
    tap(&mut rt, "drawer-clear-search");
    assert!(rt.state.phone.query.text.is_empty());
    assert!(!present(&rt, "drawer-clear-search"));
    assert!(
        present(&rt, "drawer-new-quick"),
        "clearing the search brings New quick chat back"
    );
}

#[test]
fn the_projects_sheet_greys_archived_projects_and_has_an_empty_line() {
    let mut s = showing_alpha();
    s.session.projects.store.projects.push(model::projects::Project {
        id: "p-arch".into(),
        name: "Old".into(),
        color: "#888".into(),
        path: Some("/w/old".into()),
        is_active: None,
        is_default: None,
        is_archived: Some(true),
        client: Default::default(),
    });
    let mut rt = runtime_with(s, PHONE);
    rt.update_if(|s, _| {
        s.overlays.open(crate::phone::PROJECTS);
        true
    });
    rt.frame(0.016);
    assert!(
        present(&rt, "sheet-project-p-arch"),
        "an archived project stays in the sheet"
    );
    tap(&mut rt, "sheet-project-p-arch");
    assert_eq!(
        rt.state.active_project().map(|p| p.id.as_str()),
        Some("p-a"),
        "an archived project does not switch"
    );
    rt.update_if(|s, _| {
        s.session.projects.store.projects.clear();
        true
    });
    rt.frame(0.016);
    assert!(
        texts(&rt)
            .iter()
            .any(|t| t.contains("No projects available"))
    );
}

#[test]
fn a_rename_and_its_rollback_retitle_the_open_chat_tab() {
    let mut s = seeded(&[("q1", None, 1.0)], json!({}));
    let session = json!({
        "id": "q1", "agentId": "a1", "status": "active", "title": "Title q1", "activeTurn": false,
        "openTurnId": null, "projectId": "__unassigned__"
    });
    s.session.chat.acp.sessions.insert(
        "q1".into(),
        serde_json::from_value(session).expect("a session"),
    );
    let tab = model::workspace::Tab::AgentChat {
        id: "chat-q1".into(),
        session_id: "q1".into(),
        mount_key: None,
    };
    // The tab reads the live session's title first, so the record has to follow the rename.
    assert!(s.rename_chat("q1", "Plans", "Title q1", "Title q1"));
    assert_eq!(
        crate::chat_view::tab_title(&s, &tab).as_deref(),
        Some("Plans")
    );
    s.chat_renamed("q1", s.phone.rename_seq, "Plans", Err("refused".into()));
    assert_eq!(
        crate::chat_view::tab_title(&s, &tab).as_deref(),
        Some("Title q1"),
        "the rollback retitles it too"
    );
}

fn drawer_focus(query: &str) -> (bool, bool) {
    let mut s = seeded(&[("c1", Some("p-a"), 1.0), ("c2", Some("p-a"), 2.0)], json!({}));
    s.open_chat("c1");
    s.phone.query = rune::TextEdit::new(query);
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "phone-menu");
    rt.frame(0.3);
    let focused: Vec<_> = rt.elements().into_iter().filter(|e| e.focused && !e.exiting).collect();
    let close = focused.iter().any(|e| e.key.as_deref() == Some("drawer-close"));
    let search = focused.iter().any(|e| e.label.as_deref() == Some("Search chats"));
    (close, search)
}

#[test]
fn a_leftover_search_that_hides_the_current_chat_lands_the_drawer_on_close() {
    assert_eq!(drawer_focus("Title c2"), (true, false), "the row is filtered out: Close takes focus");
    assert_eq!(drawer_focus(""), (false, false), "the row is listed: it takes focus, not the search");
}

#[test]
fn the_drawer_lists_a_switched_chat_once() {
    let mut s = seeded(&[("c0", Some("p-a"), 1.0), ("c1", Some("p-a"), 2.0)], json!({}));
    let mut list = s.session.chats.list().to_vec();
    list.iter_mut().find(|c| c.session_id == "c1").unwrap().continued_from = Some("c0".into());
    s.session.chats.replace(list);
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    assert!(present(&rt, "recent-c1"));
    assert!(!present(&rt, "recent-c0"), "the switched-from session folds into its continuer");
}

#[test]
fn the_drawer_lands_on_a_folded_row_open_on_its_older_session() {
    let mut s = seeded(&[("c0", Some("p-a"), 1.0), ("c1", Some("p-a"), 2.0)], json!({}));
    let mut list = s.session.chats.list().to_vec();
    list.iter_mut().find(|c| c.session_id == "c1").unwrap().continued_from = Some("c0".into());
    s.session.chats.replace(list);
    s.open_chat("c0");
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "phone-menu");
    rt.frame(0.3);
    let focused: Vec<_> = rt.elements().into_iter().filter(|e| e.focused && !e.exiting).map(|e| (e.key, e.label, e.text)).collect();
    assert!(focused.iter().any(|(_, _, text)| text.as_deref() == Some("Title c1")), "the folded row takes focus: {focused:?}");
}

#[test]
fn closing_a_folded_rows_rename_unedited_renames_nothing() {
    // Quick chat q0 switched to q1: the folded row shows the chain's title, "Title q0", the
    // sheet q1's own.
    let mut s = seeded(&[("q0", None, 1.0), ("q1", None, 2.0)], json!({}));
    let mut list = s.session.chats.list().to_vec();
    let q1 = list.iter_mut().find(|c| c.session_id == "q1").unwrap();
    q1.continued_from = Some("q0".into());
    q1.title = "Untitled Chat".into();
    s.session.chats.replace(list);
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    assert!(!present(&rt, "recent-q0"), "the phone's Quick chats fold");
    tap(&mut rt, "actions");
    tap(&mut rt, "recents-rename");
    // React's sheet reads the newest session's live title (`MobileRecentsList` `indexedActionsTitle`).
    assert_eq!(label(&rt, super::RENAME_FIELD), "Rename Untitled Chat");
    assert_eq!(rt.state.phone.chat_rename.as_ref().map(|e| e.text.as_str()), Some("Untitled Chat"));
    rt.update(|s, _| s.close(crate::phone::RECENTS));
    rt.frame(0.2);
    assert!(calls(&rt, WsRequestType::RenameSession).is_empty(), "the field opened with the live title");
}

/// Project chat c0 switched to c1, with a tab still on c0.
fn folded_open_on_older() -> State {
    let mut s = seeded(&[("c0", Some("p-a"), 1.0), ("c1", Some("p-a"), 2.0)], json!({}));
    let mut list = s.session.chats.list().to_vec();
    list.iter_mut().find(|c| c.session_id == "c1").unwrap().continued_from = Some("c0".into());
    s.session.chats.replace(list);
    s.open_chat("c0");
    s
}

#[test]
fn a_folded_row_open_on_its_older_session_offers_close_chat() {
    let mut rt = runtime_with(folded_open_on_older(), PHONE);
    open_drawer(&mut rt);
    crate::tests::tap_settled(&mut rt, "actions");
    assert!(present(&rt, "recents-close"), "the tab on c0 is this row's chat");
    tap(&mut rt, "recents-close");
    assert!(super::open_chat_tabs(&rt.state).is_empty(), "the tab on c0 closed");
}

#[test]
fn a_folded_row_open_on_its_older_session_focuses_that_tab() {
    let mut s = folded_open_on_older();
    let tab = super::open_chat_tabs(&s)[0].0.clone();
    let row = s.fold_switched(s.session.chats.list().iter().collect()).into_iter().next().unwrap().into_owned();
    assert_eq!(row.session_id, "c1");
    s.recents_open(&row, true);
    let tabs = super::open_chat_tabs(&s);
    assert_eq!(tabs, [(tab.clone(), "c0".to_owned())], "no second tab on c1");
    let active = model::workspace::leaves(s.session.workspace.root()).into_iter().find(|l| l.id == s.session.workspace.tree().active_pane_id).and_then(|l| l.active_tab_id.clone());
    assert_eq!(active, Some(tab));
}

/// Quick chat q0 "Title q0" switched to q1 "Untitled Chat", the sheet open on the folded row.
fn folded_quick_sheet() -> Runtime<State> {
    let mut s = seeded(&[("q0", None, 1.0), ("q1", None, 2.0)], json!({}));
    let mut list = s.session.chats.list().to_vec();
    let q1 = list.iter_mut().find(|c| c.session_id == "q1").unwrap();
    q1.continued_from = Some("q0".into());
    q1.title = "Untitled Chat".into();
    s.session.chats.replace(list);
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    assert!(!present(&rt, "recent-q0"), "the phone's Quick chats fold");
    tap(&mut rt, "actions");
    rt
}

#[test]
fn a_folded_quick_sheet_reads_the_newest_sessions_live_title() {
    let mut rt = folded_quick_sheet();
    assert!(texts(&rt).iter().any(|t| t == "Untitled Chat"), "{:?}", texts(&rt));
    // Another device renames q1 while the sheet is open.
    rt.update_if(|s, _| {
        let mut list = s.session.chats.list().to_vec();
        list.iter_mut().find(|c| c.session_id == "q1").unwrap().title = "Remote".into();
        s.session.chats.replace(list);
        true
    });
    rt.frame(0.2);
    assert!(texts(&rt).iter().any(|t| t == "Remote"), "{:?}", texts(&rt));
}

#[test]
fn a_folded_quick_rename_refusal_puts_back_the_newest_sessions_title() {
    let mut rt = folded_quick_sheet();
    tap(&mut rt, "recents-rename");
    typed(&mut rt, "Plans");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(0.2);
    let sent = calls(&rt, WsRequestType::RenameSession);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({ "sessionId": "q1", "title": "Plans" }));
    rt.update_if(|s, _| {
        s.apply(Output::Reply {
            call: sent[0].0,
            result: Err(WsError { code: "NOT_FOUND".into(), message: "persisted session not found".into(), details: None }),
        });
        true
    });
    assert_eq!(rt.state.session.chats.get("q1").map(|c| c.title.as_str()), Some("Untitled Chat"), "never the folded title");
}

#[test]
fn the_recents_sheet_closes_once_its_chat_leaves_the_list() {
    let mut rt = folded_quick_sheet();
    assert!(present(&rt, "recents-delete"));
    rt.update_if(|s, _| {
        s.session.chats.list_mut().retain(|c| c.session_id != "q1");
        true
    });
    rt.update_if(|s, _| s.close_gone_chat_overlays());
    rt.frame(0.3);
    assert!(rt.state.recents_row().is_none(), "a gone chat has no row to act on");
    assert!(!rt.state.overlays.is_open(crate::phone::RECENTS), "Back never lands on a sheet nobody sees");
    assert!(rt.state.overlays.is_open(crate::DRAWER), "the drawer under it stays");
}

/// A chat is named after its first message, which can be long. Its status, time and ⋯ stay on screen.
#[test]
fn a_long_chat_title_is_cut_and_its_menu_button_stays_on_screen() {
    let title = "Find out why the nightly build fails on the second runner when the cache was written by the first one";
    let mut s = seeded(&[("c1", Some("p-a"), DAY)], json!({}));
    s.session.chats.list_mut().iter_mut().find(|c| c.session_id == "c1").expect("the chat").title = title.into();
    let mut rt = runtime_with(s, PHONE);
    open_drawer(&mut rt);
    for _ in 0..10 {
        rt.frame(0.1);
    }
    let row = element(&rt, "recent-c1");
    let inside = |e: &rune::ElementInfo| !e.exiting && e.path.starts_with(&row.path);
    let elements = rt.elements();
    let words = elements.iter().find(|e| inside(e) && e.text.as_deref() == Some(title)).expect("the title");
    let more = elements.iter().find(|e| inside(e) && e.key.as_deref() == Some("actions")).expect("the menu button").rect;
    let drawer = element(&rt, crate::DRAWER).rect;
    assert!(words.text_cut, "the title is cut");
    assert!(words.rect[0] + words.rect[2] <= more[0], "before the menu button: {:?} {more:?}", words.rect);
    assert!(more[2] >= 44.0 && more[0] + more[2] <= drawer[0] + drawer[2], "which is whole, in the drawer: {more:?} {drawer:?}");
}
