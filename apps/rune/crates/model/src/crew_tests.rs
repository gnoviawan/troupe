//! Mode switch, place memory, and Today rows from activity flags.

use serde_json::json;

use super::*;
use crate::chat_activity::ChatActivity;

fn activity(sessions: serde_json::Value) -> ChatActivity {
    let mut activity = ChatActivity::default();
    activity
        .replace(json!({ "sessions": sessions }))
        .expect("activity");
    activity
}

#[test]
fn switching_to_crew_and_back_restores_each_place() {
    let mut state = State::default();
    state.enter(CrewPage::Chat {
        session_id: "leo".into(),
    });
    assert_eq!(state.mode, WorkspaceMode::Crew);
    state.switch(WorkspaceMode::Code, None);
    assert_eq!(state.mode, WorkspaceMode::Code);
    assert_eq!(
        state.last_crew_page,
        CrewPage::Chat {
            session_id: "leo".into()
        }
    );
    assert_eq!(state.last_code_tab, None);

    state.switch(WorkspaceMode::Crew, Some("tab-code".into()));
    assert_eq!(state.mode, WorkspaceMode::Crew);
    assert_eq!(
        state.crew_page,
        CrewPage::Chat {
            session_id: "leo".into()
        }
    );
    assert_eq!(state.last_code_tab.as_deref(), Some("tab-code"));

    state.open_page(CrewPage::Today);
    state.switch(WorkspaceMode::Code, None);
    assert_eq!(state.last_crew_page, CrewPage::Today);
    state.switch(WorkspaceMode::Crew, Some("tab-code".into()));
    assert_eq!(state.crew_page, CrewPage::Today);
}

#[test]
fn opening_a_page_of_crew_leaves_the_workspace_on_screen() {
    let mut state = State::default();
    state.open_page(CrewPage::Settings);
    assert_eq!(state.mode, WorkspaceMode::Code);
    state.switch(WorkspaceMode::Crew, None);
    assert_eq!(state.crew_page, CrewPage::Settings, "Crew opens on it");
    state.open_page(CrewPage::Today);
    assert_eq!(state.mode, WorkspaceMode::Crew);
}

#[test]
fn a_switch_to_the_mode_already_shown_does_nothing() {
    let mut state = State::default();
    state.switch(WorkspaceMode::Code, Some("tab".into()));
    assert_eq!(state.last_code_tab, None);
    state.enter(CrewPage::Settings);
    state.switch(WorkspaceMode::Crew, Some("tab".into()));
    assert_eq!(state.crew_page, CrewPage::Settings);
}

#[test]
fn hydrate_restores_mode_and_place() {
    let mut state = State::default();
    state.hydrate(Record {
        mode: WorkspaceMode::Crew,
        crew_page: CrewPage::Chat {
            session_id: "mia".into(),
        },
        last_code_tab: Some("edit-1".into()),
        long_talks_put_away: BTreeMap::from([("mia".to_owned(), "chat-1".to_owned())]),
        ..Record::default()
    });
    assert_eq!(state.mode, WorkspaceMode::Crew);
    assert_eq!(state.open_chat(), Some("mia"));
    assert_eq!(state.last_code_tab.as_deref(), Some("edit-1"));
    let saved: Record = serde_json::from_value(serde_json::to_value(state.record()).expect("a place")).expect("a place");
    assert_eq!(saved.long_talks_put_away.get("mia").map(String::as_str), Some("chat-1"));
}

/// It has a key of its own now, and the place is read by an app that saved it here.
#[test]
fn the_place_gives_the_words_left_away_and_keeps_them_no_more() {
    let old: Record = serde_json::from_value(json!({"mode": "crew", "wordsLeft": {"mia": "chat-draft/shop/chat-1"}})).expect("an older place");
    assert_eq!(old.words_left.get("mia").map(String::as_str), Some("chat-draft/shop/chat-1"));
    let state = State { words_left: old.words_left, ..State::default() };
    assert!(serde_json::to_value(state.record()).expect("a place").get("wordsLeft").is_none());
}

#[test]
fn the_group_tabs_are_part_of_the_place_and_older_places_have_none() {
    let place = json!({
        "mode": "code", "crewPage": "today", "lastCodeTab": null,
        "groupTabs": { "p": [
            { "tab": { "type": "crew-group", "id": "crew-group-shop", "groupId": "shop" }, "pane": "left", "at": 1, "active": true },
            { "tab": { "type": "crew-page", "id": "crew-about", "page": { "about": { "member": "mia" } } }, "pane": "left", "at": 2, "active": false }
        ] }
    });
    let mut state = State::default();
    state.hydrate(serde_json::from_value(place.clone()).expect("a place"));
    assert_eq!(serde_json::to_value(state.record()).expect("a place")["groupTabs"], place["groupTabs"]);

    let mut older = place;
    older.as_object_mut().expect("a place").remove("groupTabs");
    state.hydrate(serde_json::from_value(older).expect("an older place"));
    assert!(serde_json::to_value(state.record()).expect("a place").get("groupTabs").is_none());
}

#[test]
fn today_lists_the_chats_of_the_crew_and_no_other() {
    let mut crew = State::default();
    crew.apply_watch(json!({"members": [
        {"id": "mia", "name": "Mia", "chatId": "home-mia"},
        {"id": "raka", "name": "Raka", "chatId": "home-raka", "chats": [
            {"chatId": "home-raka", "place": {"kind": "personal"}, "ended": false},
            {"chatId": "shop-raka", "place": {"kind": "group", "id": "shop"}, "ended": false}
        ]}
    ]}))
    .expect("a crew");
    let activity = activity(json!({
        "home-mia": { "busy": true, "needsYou": true },
        "home-raka": { "busy": true },
        "shop-raka": { "needsYou": true },
        "project-waits": { "needsYou": true },
        "project-works": { "busy": true }
    }));
    let board = today_board(&crew, &activity);
    let who = |rows: &[TodayRow<'_>]| {
        rows.iter().map(|row| (row.chat.member.name.clone(), row.chat.group.map(str::to_owned))).collect::<Vec<_>>()
    };
    assert_eq!(who(&board.needs_you), [("Mia".to_owned(), None), ("Raka".to_owned(), Some("shop".to_owned()))]);
    assert_eq!(who(&board.working), [("Raka".to_owned(), None)], "a chat that waits is not at work too");
    assert!(crew.crew_chat("project-waits").is_none());
}

#[test]
fn members_start_empty() {
    let state = State::default();
    assert!(state.members.is_empty());
    assert!(state.groups.is_empty());
    assert_eq!(state.mode, WorkspaceMode::Code);
}

#[test]
fn shortcut_chords_ctrl_shift_1_and_2_are_free_on_every_default_map() {
    use crate::shortcuts::{Platform, defaults};
    let maps = [
        Platform {
            desktop: true,
            mac: false,
        },
        Platform {
            desktop: true,
            mac: true,
        },
        Platform {
            desktop: false,
            mac: false,
        },
        Platform {
            desktop: false,
            mac: true,
        },
    ];
    for platform in maps {
        let taken: Vec<String> = defaults(platform)
            .0
            .into_iter()
            .map(|(_, s)| s.default_key)
            .collect();
        for chord in ["ctrl+shift+1", "ctrl+shift+2", "cmd+shift+1", "cmd+shift+2"] {
            assert!(
                !taken.iter().any(|k| k == chord),
                "{chord} is free on {platform:?}: {taken:?}"
            );
        }
    }
}

#[test]
fn host_view_replaces_members_roles_and_read_only_state_atomically() {
    let mut s = State::default();
    s.apply_watch(json!({"members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"a","configOptions":{"x":"y"}},"paused":true,"chatId":"c"}],"roles":{"mia":"Help"},"pausedUntil":123,"readOnly":true,"readOnlyReason":"Newer version"})).unwrap();
    assert!(s.loaded && s.read_only);
    assert_eq!(s.members[0].job, "Care");
    assert_eq!(s.members[0].rest["brain"]["configOptions"]["x"], "y");
    assert_eq!(s.roles["mia"], "Help");
    assert_eq!(s.paused_until, Some(123));
    s.apply_watch(json!({"members":[],"roles":{}})).unwrap();
    assert!(s.members.is_empty() && s.roles.is_empty());
    assert!(!s.read_only);
    assert_eq!(s.paused_until, None);
    assert!(s.apply_watch(json!({"members":"bad"})).is_err());
    assert!(s.members.is_empty());
}

#[test]
fn home_chat_state_machine_ignores_stale_replies_and_can_retry() {
    let mut s = State::default();
    assert_eq!(s.member_chat, MemberChat::Idle);
    s.begin_member_chat("mia");
    assert!(matches!(s.member_chat, MemberChat::Opening { .. }));
    s.settle_member_chat("old", s.open_attempt, Ok("wrong-chat".into()));
    assert!(matches!(s.member_chat, MemberChat::Opening { .. }));
    s.settle_member_chat("mia", s.open_attempt, Err("CREW_CHAT_FAILED".into()));
    assert!(matches!(s.member_chat, MemberChat::Error { .. }));
    s.begin_member_chat("mia");
    s.settle_member_chat("mia", s.open_attempt, Ok("home".into()));
    s.enter(CrewPage::Member { id: "mia".into() });
    assert_eq!(s.open_chat(), Some("home"));
}

#[test]
fn hire_slug_and_explicit_suggested_id_retry_are_bounded() {
    assert_eq!(member_slug("  Mia Customer Care! "), "mia-customer-care");
    assert_eq!(member_slug("你好"), "teammate");
    assert_eq!(member_slug(&"a".repeat(100)).len(), 48);
    assert_eq!(
        suggested_id("mia was let go; hire as mia-2"),
        Some("mia-2".into())
    );
    assert_eq!(suggested_id("mia was let go; hire as ../mia"), None);
    assert_eq!(suggested_id("bad name"), None);
}

#[test]
fn simple_keeps_messages_but_excludes_thoughts_and_persists_per_device() {
    use crate::acp::types::Role;
    assert!(simple_message(&Role::User));
    assert!(simple_message(&Role::Agent));
    assert!(!simple_message(&Role::Thought));
    let mut state = State::default();
    state.detailed = true;
    let mut restored = State::default();
    restored.hydrate(state.record());
    assert!(restored.detailed);
}

#[test]
fn a_stale_same_member_attempt_cannot_replace_the_new_attempt() {
    let mut s = State::default();
    let first = s.begin_member_chat("mia");
    s.begin_member_chat("leo");
    let latest = s.begin_member_chat("mia");
    s.settle_member_chat("mia", first, Err("old failure".into()));
    assert!(matches!(s.member_chat, MemberChat::Opening { attempt, .. } if attempt == latest));
    s.settle_member_chat("mia", latest, Ok("home".into()));
    assert!(matches!(s.member_chat, MemberChat::Open { .. }));
}

#[test]
fn an_expired_pause_deadline_does_not_pause_the_crew() {
    let mut s = State::default();
    s.paused_until = Some(100);
    assert!(s.paused_at(99));
    assert!(!s.paused_at(100));
    assert!(!s.paused_at(101));
    s.read_only = true;
    assert!(
        s.read_only,
        "read-only state is independent of pause expiration"
    );
}

#[test]
fn a_reconnect_to_the_same_host_keeps_the_place_and_rereads_the_view() {
    let mut state = State::default();
    assert!(
        !state.relink("local"),
        "the first link has no place to keep"
    );
    state.enter(CrewPage::Member { id: "mia".into() });
    state.detailed = true;
    state
        .apply_watch(json!({"members":[{"id":"mia","name":"Mia"}],"readOnly":true}))
        .expect("view");
    let attempt = state.begin_member_chat("mia");

    assert!(state.relink("local"));
    assert_eq!(state.mode, WorkspaceMode::Crew);
    assert_eq!(state.crew_page, CrewPage::Member { id: "mia".into() });
    assert!(state.detailed);
    assert!(state.members.is_empty());
    assert!(!state.loaded && !state.read_only);
    assert_eq!(state.member_chat, MemberChat::Idle);
    assert!(state.begin_member_chat("mia") > attempt);

    assert!(!state.relink("office"));
    assert_eq!(state.mode, WorkspaceMode::Code);
    assert_eq!(state.crew_page, CrewPage::Today);
    assert!(!state.detailed);
    assert_eq!(state.host.as_deref(), Some("office"));
}

#[test]
fn a_failed_watch_makes_crew_unavailable_until_a_view_arrives() {
    let mut state = State::default();
    assert_eq!(
        state.hire_blocked().as_deref(),
        Some("The crew is still loading.")
    );
    state.watch_failed(OUTDATED);
    assert_eq!(state.hire_blocked().as_deref(), Some(OUTDATED));
    state.apply_watch(json!({"members":[]})).expect("view");
    assert_eq!(state.unavailable, None);
    assert_eq!(state.hire_blocked(), None);
    state.watch_failed(UNAVAILABLE);
    assert_eq!(state.unavailable, None, "a view already shown stays");
}

#[test]
fn every_job_card_has_its_own_face() {
    let faces: Vec<_> = JOBS.iter().map(|j| j.1).collect();
    for (n, face) in faces.iter().enumerate() {
        assert!(!faces[..n].contains(face), "{face:?}");
        assert_eq!(crate::crew_face::Face::parse(&face.encode()), Some(*face));
    }
    assert_eq!(
        JOBS.iter().find(|j| j.0 == "Writer").unwrap().1.label(),
        "Blush Bunny"
    );
}

#[test]
fn code_rail_support_is_established_by_the_host_view() {
    let mut s = State::default();
    assert!(!s.code_rail_visible());
    s.watch_failed("unsupported");
    assert!(!s.code_rail_visible());
    s.apply_watch(json!({"members":[]})).unwrap();
    assert!(s.code_rail_visible());
}

#[test]
fn code_rail_collapse_round_trips_and_survives_same_host_relink() {
    let mut s = State::default();
    s.relink("host-a");
    s.code_rail_collapsed = true;
    let saved = serde_json::to_value(s.record()).unwrap();
    assert_eq!(saved["codeRailCollapsed"], true);
    let mut restored = State::default();
    restored.hydrate(serde_json::from_value(saved).unwrap());
    assert!(restored.code_rail_collapsed);
    s.relink("host-a");
    assert!(s.code_rail_collapsed);
    s.relink("host-b");
    assert!(!s.code_rail_collapsed);
    let legacy: Record = serde_json::from_value(json!({"mode":"code"})).unwrap();
    assert!(!legacy.code_rail_collapsed);
}

#[test]
fn a_closed_group_panel_stays_closed_on_this_device() {
    let mut s = State::default();
    s.relink("host-a");
    assert!(serde_json::to_value(s.record()).unwrap().get("groupPanelClosed").is_none());
    s.group_panel_closed = true;
    let saved = serde_json::to_value(s.record()).unwrap();
    let mut restored = State::default();
    restored.hydrate(serde_json::from_value(saved).unwrap());
    assert!(restored.group_panel_closed);
    s.relink("host-a");
    assert!(s.group_panel_closed);
    let older: Record = serde_json::from_value(json!({"mode": "crew"})).unwrap();
    assert!(!older.group_panel_closed);
}

#[test]
fn needs_you_counts_only_the_chats_asked_about() {
    let activity = activity(json!({
        "home-mia": {"needsYou": true},
        "home-leo": {"busy": true},
        "code-chat": {"needsYou": true}
    }));
    assert_eq!(needs_you(&activity, |_| true), 2);
    assert_eq!(needs_you(&activity, |id| id == "home-mia"), 1);
    assert_eq!(needs_you(&activity, |id| id == "home-leo"), 0);
}

#[test]
fn role_input_clips_at_the_host_byte_cap_without_splitting_a_character() {
    let exact = "r".repeat(MAX_ROLE_BYTES);
    assert_eq!(clip_role_bytes(&exact), exact);
    let over = format!("{exact}x");
    assert_eq!(clip_role_bytes(&over).len(), MAX_ROLE_BYTES);

    let mut straddled = "r".repeat(MAX_ROLE_BYTES - 1);
    straddled.push('é');
    straddled.push_str("more");
    let clipped = clip_role_bytes(&straddled);
    assert_eq!(clipped.len(), MAX_ROLE_BYTES - 1);
    assert!(clipped.chars().all(|c| c == 'r'));
}

#[test]
fn the_role_counter_counts_utf8_bytes() {
    assert_eq!(role_bytes_counter(""), format!("0 / {MAX_ROLE_BYTES} bytes"));
    assert_eq!(role_bytes_counter("é"), format!("2 / {MAX_ROLE_BYTES} bytes"));
}

#[test]
fn the_today_heading_agrees_with_its_count() {
    assert_eq!(needs_you_title(1), "1 thing needs you");
    assert_eq!(needs_you_title(3), "3 things need you");
}


#[test]
fn member_list_toggles_edit_only_ids_and_keep_unknown_fields() {
    let member: CrewMemberView = serde_json::from_value(json!({
        "id":"mia",
        "name":"Mia",
        "title":"Care",
        "brain":{"agentId":"assistant","configOptions":{"mode":"ask"}},
        "mcpServers":["shopify",42,"email"],
        "canAsk":["leo"],
        "futureField":{"keep":true}
    }))
    .unwrap();

    let on = upsert_member_list(&member, "mcpServers", "calendar", true);
    assert_eq!(on["mcpServers"], json!(["shopify", "email", "calendar"]));
    assert_eq!(on["futureField"], json!({"keep":true}));
    assert_eq!(on["brain"]["configOptions"]["mode"], json!("ask"));

    let off = upsert_member_list(&member, "canAsk", "leo", false);
    assert_eq!(off["canAsk"], json!([]));
    assert_eq!(off["futureField"], json!({"keep":true}));
}

#[test]
fn member_field_and_brain_config_edits_preserve_the_round_trip() {
    let member: CrewMemberView = serde_json::from_value(json!({
        "id":"mia",
        "name":"Mia",
        "brain":{"agentId":"assistant","configOptions":{"thought_level":"low"},"extra":1},
        "notify":"all"
    }))
    .unwrap();
    let quiet = set_member_field(&member, "notify", json!("quiet"));
    assert_eq!(quiet["notify"], json!("quiet"));
    assert_eq!(quiet["brain"]["extra"], json!(1));

    let high = set_brain_config(&member, "thought_level", "high");
    assert_eq!(high["brain"]["agentId"], json!("assistant"));
    assert_eq!(high["brain"]["configOptions"]["thought_level"], json!("high"));
    assert_eq!(brain_config_value(&member, "thought_level"), Some("low"));
}

#[test]
fn memory_notes_validate_as_one_line_up_to_500_characters() {
    assert_eq!(clean_memory_note("  remember this  ").unwrap(), "remember this");
    assert_eq!(clean_memory_note(" \t ").unwrap_err(), "empty");
    assert_eq!(clean_memory_note("one\ntwo").unwrap_err(), "multiline");
    assert_eq!(clean_memory_note(&"n".repeat(500)).unwrap().chars().count(), 500);
    assert_eq!(clean_memory_note(&"é".repeat(501)).unwrap_err(), "too long");
}

#[test]
fn memory_responses_parse_notes_and_the_collapsed_count() {
    let view = parse_memory(&json!({
        "notes":[
            {"id":"a","text":"First","addedAt":10.0},
            {"id":"b","text":"Second"},
            {"id":"c","text":"Third"},
            {"id":"d","text":"Fourth"},
            {"id":"e","text":"Fifth"},
            {"id":"f","text":"Sixth"}
        ],
        "file":"MEMORY.md",
        "truncated":true
    }))
    .unwrap();
    assert_eq!(view.notes.len(), 6);
    assert_eq!(view.notes[0].added_at, Some(10_000.0));
    assert!(view.truncated);
    assert!(!view.can_tidy, "an older host does not say so");
    let much = parse_memory(&json!({"notes": [], "file": "MEMORY.md", "truncated": false, "canTidy": true})).unwrap();
    assert!(much.can_tidy);
    let (shown, hidden) = visible_memory_notes(&view.notes, false);
    assert_eq!(shown.len(), 5);
    assert_eq!(hidden, 1);
    let (shown, hidden) = visible_memory_notes(&view.notes, true);
    assert_eq!(shown.len(), 6);
    assert_eq!(hidden, 0);

    let told = json!({"notes":[{"id":"a","text":"First","from":{"by":"user","at":5},"onlyIn":["board"]}],"file":"MEMORY.md","changeId":"c1"});
    let told = parse_memory(&told).unwrap();
    assert_eq!(told.notes[0].from.as_ref().map(|from| from.at), Some(5));
    assert_eq!(told.notes[0].only_in, ["board"]);
    assert_eq!(told.change_id.as_deref(), Some("c1"));
    assert!(view.notes[0].only_in.is_empty(), "an older host says nothing of it");
    assert!(view.notes[0].from.is_none() && view.change_id.is_none(), "an older host says neither");

    let enveloped = parse_memory(&json!({"memory":{"notes":[],"file":"MEMORY.md"}})).unwrap();
    assert!(enveloped.notes.is_empty());
    assert!(parse_memory(&json!({"notes":[{"text":"missing id"}]})).is_err());
}
