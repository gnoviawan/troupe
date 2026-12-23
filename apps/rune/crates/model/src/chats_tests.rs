use super::*;

fn reply() -> Vec<Chat> {
    serde_json::from_value(serde_json::json!([
        { "sessionId": "old", "projectId": "matrix-alpha", "title": "Older", "lastActivityAt": 10.0, "status": "active" },
        { "sessionId": "quick", "projectId": "__unassigned__", "kind": "quick", "title": "", "lastActivityAt": 30.0 },
        { "sessionId": "legacy", "projectId": "__unassigned__", "title": "Legacy", "lastActivityAt": 5.0 },
        { "sessionId": "new", "projectId": "matrix-alpha", "title": "Newer", "lastActivityAt": 20.0, "startedBy": "old" }
    ]))
    .unwrap()
}

#[test]
fn a_reply_lists_newest_first_and_splits_quick_chats() {
    let mut chats = Chats::default();
    chats.replace(reply());
    let alpha: Vec<&str> = chats
        .of_project("matrix-alpha")
        .map(|c| c.session_id.as_str())
        .collect();
    assert_eq!(alpha, ["new", "old"]);
    let quick: Vec<&str> = chats.quick().map(Chat::label).collect();
    assert_eq!(quick, ["New chat"]);
    assert!(chats.is_loaded);
    let new = chats.get("new").expect("new");
    assert_eq!(new.started_by.as_deref(), Some("old"));
}

#[test]
fn a_removed_chat_leaves_the_lists() {
    let mut chats = Chats::default();
    chats.replace(reply());
    chats.remove("new");
    assert_eq!(chats.of_project("matrix-alpha").count(), 1);
    assert!(chats.get("new").is_none());
}

#[test]
fn a_host_quick_chat_is_quick_by_kind_not_by_a_missing_project() {
    let mut chats = Chats::default();
    chats.replace(reply());
    let quick: Vec<&str> = chats.quick().map(|c| c.session_id.as_str()).collect();
    assert_eq!(quick, ["quick"], "the host's `__unassigned__` + `kind: quick` row is a quick chat; a legacy unassigned row is not");
    assert!(chats.get("quick").is_some_and(Chat::is_quick));
    assert!(!chats.get("legacy").is_some_and(Chat::is_quick));
}

#[test]
fn a_crew_members_chat_is_known_but_in_no_list() {
    let mut chats = Chats::default();
    let mut list = reply();
    list.extend(
        serde_json::from_value::<Vec<Chat>>(serde_json::json!([
            { "sessionId": "ada", "kind": "crew", "title": "Ada", "cwd": "/state/crew/members/ada", "lastActivityAt": 40.0 }
        ]))
        .unwrap(),
    );
    chats.replace(list);
    assert!(chats.quick().all(|c| c.session_id != "ada"));
    let mentioned_in_a_quick_chat: Vec<&str> = chats.of_project("__unassigned__").map(|c| c.session_id.as_str()).collect();
    assert_eq!(mentioned_in_a_quick_chat, ["quick", "legacy"]);
    let ada = chats.get("ada").expect("Crew still finds the chat's row");
    assert!(ada.is_crew() && !ada.is_quick());
    assert_eq!(ada.cwd.as_deref(), Some("/state/crew/members/ada"));
    assert_eq!(ada.project(), None);
    assert_eq!(ada.project_id.as_deref(), Some("__unassigned__"), "the project its session has, which the composer's account and draft go by");
}

#[test]
fn the_unassigned_sentinel_names_no_project() {
    let mut chats = Chats::default();
    chats.replace(reply());
    assert_eq!(chats.get("quick").and_then(Chat::project), None);
    assert_eq!(chats.get("legacy").and_then(Chat::project), None);
    assert_eq!(chats.get("new").and_then(Chat::project), Some("matrix-alpha"));
}

#[test]
fn a_label_blank_by_string_trim_reads_new_chat() {
    let chat = |title: &str| Chat { title: title.to_owned(), ..reply().remove(0) };
    assert_eq!(chat("\u{feff} ").label(), "New chat", "String.trim strips U+FEFF");
    assert_eq!(chat("\u{85}").label(), "\u{85}", "and keeps U+0085, as the rename does");
}

#[test]
fn a_null_or_placeholder_title_is_not_a_name() {
    let chats: Vec<Chat> = serde_json::from_value(serde_json::json!([
        { "sessionId": "a", "title": null },
        { "sessionId": "b", "title": "  " },
        { "sessionId": "c", "title": "Fix the login form" }
    ]))
    .unwrap();
    assert_eq!(chats[0].title, UNTITLED_HOST_TITLE, "null reads as the host's placeholder");
    let named: Vec<Option<&str>> = chats.iter().map(Chat::named_title).collect();
    assert_eq!(named, [None, None, Some("Fix the login form")]);
}

#[test]
fn a_switch_chain_folds_to_its_newest_session() {
    let list: Vec<Chat> = serde_json::from_value(serde_json::json!([
        { "sessionId": "b", "projectId": "p", "title": "Untitled Chat", "continuedFrom": "a", "createdAt": 5.0, "lastActivityAt": 30.0 },
        { "sessionId": "c", "projectId": "p", "title": "Alone", "createdAt": 1.0, "lastActivityAt": 20.0 },
        { "sessionId": "a", "projectId": "p", "title": "First", "createdAt": 2.0, "lastActivityAt": 40.0 }
    ]))
    .unwrap();
    let rows = fold_chains(list.iter().collect(), |c| c.continued_from.as_deref());
    let ids: Vec<&str> = rows.iter().map(|c| c.session_id.as_str()).collect();
    assert_eq!(ids, ["b", "c"]);
    assert_eq!(rows[0].title, "First", "the newest real title of the chain");
    assert_eq!((rows[0].created_at, rows[0].last_activity_at), (2.0, 40.0));
    assert_eq!(rows[0].absorbed, ["a"]);
    assert!(rows[0].shows("a") && rows[0].shows("b") && !rows[0].shows("c"));
}

#[test]
fn a_chosen_title_shows_even_when_it_reads_like_the_placeholder() {
    let list: Vec<Chat> = serde_json::from_value(serde_json::json!([
        { "sessionId": "b", "projectId": "p", "title": "Untitled Chat 2", "titleSource": "local_alias", "continuedFrom": "a", "lastActivityAt": 30.0 },
        { "sessionId": "a", "projectId": "p", "title": "Plans", "lastActivityAt": 20.0 }
    ]))
    .unwrap();
    let rows = fold_chains(list.iter().collect(), |c| c.continued_from.as_deref());
    assert_eq!(rows[0].title, "Untitled Chat 2", "the user's own title (`localAlias`)");
}

#[test]
fn an_edge_to_an_unlisted_chat_leaves_the_row_alone() {
    let list: Vec<Chat> = serde_json::from_value(serde_json::json!([
        { "sessionId": "b", "projectId": "p", "title": "B", "continuedFrom": "gone", "lastActivityAt": 3.0 }
    ]))
    .unwrap();
    let rows = fold_chains(list.iter().collect(), |c| c.continued_from.as_deref());
    assert!(matches!(rows[0], std::borrow::Cow::Borrowed(_)));
    assert!(rows[0].absorbed.is_empty());
}
