//! Member edits send only what changed; a reconnect keeps this device's place; a host
//! without Crew says so instead of loading forever.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::tests::{connected, present, runtime_with, tap};
use model::crew::{CrewPage, MemberChat, WorkspaceMode};

fn last_upsert(s: &State) -> Value {
    s.session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Call {
                kind: WsRequestType::CrewMemberUpsert,
                payload,
                ..
            } => Some(payload.clone()),
            _ => None,
        })
        .expect("an upsert was sent")
}

fn open_chat_requests(s: &State) -> usize {
    s.session
        .sync
        .sent
        .iter()
        .filter(|c| {
            matches!(
                c,
                Command::Call {
                    kind: WsRequestType::CrewMemberOpenChat,
                    ..
                }
            )
        })
        .count()
}

fn toast_titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

#[test]
fn reselecting_the_same_agent_keeps_a_custom_model() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update(|s, _| {
        s.crew_ui.editor.as_mut().unwrap().model = rune::TextEdit::new("custom-model");
    });
    tap(&mut rt, "crew-runs-on");
    tap(&mut rt, "crew-runs-on-menu-item0");
    assert_eq!(
        rt.state.crew_ui.editor.as_ref().unwrap().model.text,
        "custom-model",
        "the unchanged agent keeps the typed model"
    );
    rt.state
        .crew_ui
        .editor
        .as_mut()
        .unwrap()
        .pick_agent("other-agent");
    assert_eq!(rt.state.crew_ui.editor.as_ref().unwrap().model.text, "");
}

#[test]
fn a_role_at_the_host_byte_limit_saves() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("mia"));
    let role = "r".repeat(model::crew::MAX_ROLE_BYTES);
    s.crew_ui.editor.as_mut().unwrap().role = rune::TextEdit::new(&role);
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s)["role"], json!(role));
}

#[test]
fn over_limit_role_input_clips_at_a_whole_character() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("mia"));
    let mut role = "r".repeat(model::crew::MAX_ROLE_BYTES - 1);
    role.push('é');
    role.push_str("more");
    let e = s.crew_ui.editor.as_mut().unwrap();
    e.role = rune::TextEdit::new(role);
    e.clip_role();
    assert_eq!(e.role.text.len(), model::crew::MAX_ROLE_BYTES - 1);
    assert!(e.role.text.chars().all(|c| c == 'r'));
}

#[test]
fn the_role_byte_counter_shows_only_near_the_cap() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("mia"));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "crew-hire-role-counter"));
    let mut s = rt.state;
    let long = "r ".repeat(model::crew::MAX_ROLE_BYTES / 2 - 8);
    s.crew_ui.editor.as_mut().unwrap().role = rune::TextEdit::new(long);
    let expected = model::crew::role_bytes_counter(&s.crew_ui.editor.as_ref().unwrap().role.text);
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-hire-role-counter"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(expected.as_str())),
        "missing counter {expected:?}"
    );
}

#[test]
fn editing_only_the_title_sends_no_role() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("mia"));
    s.crew_ui.editor.as_mut().unwrap().title = rune::TextEdit::new("Support lead");
    s.save_crew_member(false);
    let sent = last_upsert(&s);
    assert_eq!(sent["member"]["title"], json!("Support lead"));
    assert_eq!(sent.get("role"), None);
}

#[test]
fn a_changed_role_is_sent() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("mia"));
    s.crew_ui.editor.as_mut().unwrap().role = rune::TextEdit::new("Answer every ticket.");
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s)["role"], json!("Answer every ticket."));
}

#[test]
fn editing_a_member_without_a_role_never_shows_the_template() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("leo"));
    assert_eq!(s.crew_ui.editor.as_ref().unwrap().role.text, "");
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s).get("role"), None);
}

#[test]
fn a_truncated_role_can_still_be_renamed() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.crew
        .apply_watch(json!({
            "members": [{"id":"mia","name":"Mia","title":"Customer care","brain":{"agentId":"assistant"}}],
            "roles": {"mia": "Help customers. Ask before"},
            "truncatedRoles": ["mia"]
        }))
        .unwrap();
    s.edit_crew_member(Some("mia"));
    assert!(s.crew_ui.editor.is_some(), "the sheet opens");
    s.crew_ui.editor.as_mut().unwrap().name = rune::TextEdit::new("Mia Chen");
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(
        present(&rt, "crew-hire-role-locked"),
        "the Role field says why it is off"
    );
    let mut s = rt.state;
    s.save_crew_member(false);
    let sent = last_upsert(&s);
    assert_eq!(sent["member"]["name"], json!("Mia Chen"));
    assert_eq!(sent.get("role"), None);
}

#[test]
fn a_reconnect_to_the_same_host_keeps_mode_page_and_detail() {
    let mut s = connected();
    let crew = || Output::WatchState {
        watch: WsWatchName::Crew,
        scope: String::new(),
        state: json!({"members":[{"id":"mia","name":"Mia","brain":{"agentId":"assistant"}}]}),
    };
    s.apply(crew());
    s.open_crew_member("mia");
    s.crew.detailed = true;
    let opened = open_chat_requests(&s);

    s.begin();
    assert_eq!(s.crew.mode, WorkspaceMode::Crew);
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "mia".into() });
    assert!(s.crew.detailed);
    assert!(
        s.crew.members.is_empty() && !s.crew.loaded,
        "the host view is read again"
    );
    assert_eq!(s.crew.member_chat, MemberChat::Idle);

    let place = model::crew::Record {
        mode: WorkspaceMode::Code,
        ..Default::default()
    };
    s.apply(Output::WatchState {
        watch: WsWatchName::Store,
        scope: s.device_key(model::crew::KEY),
        state: json!({"exists":true,"value":model::persistence::stored(serde_json::to_value(place).unwrap())}),
    });
    assert_eq!(s.crew.mode, WorkspaceMode::Crew, "the place on screen wins");
    s.apply(crew());
    assert_eq!(
        open_chat_requests(&s),
        opened + 1,
        "the home chat opens again"
    );
}

#[test]
fn an_unanswered_let_go_after_a_host_replacement_says_it_may_not_have_finished() {
    let mut s = connected();
    s.session.host = Some(crate::host::Host::quiet());
    crate::crew::members_scene(&mut s);
    s.crew_ui.let_go = Some("mia".into());
    s.let_go_crew_member();
    s.connect(crate::host::Host::quiet());
    let titles = toast_titles(&s);
    assert!(
        titles
            .iter()
            .any(|t| t == "The change may not have finished"),
        "{titles:?}"
    );
    assert!(
        !titles.iter().any(|t| t == "Could not update the member"),
        "{titles:?}"
    );
    assert!(!s.crew_ui.mutation_pending);
}

#[test]
fn a_host_without_crew_says_so_and_blocks_hire_with_the_reason() {
    let mut s = State::default();
    crate::crew::shell_scene(&mut s);
    s.apply(Output::WatchRefused {
        watch: WsWatchName::Crew,
        scope: String::new(),
        error: WsError {
            code: "unsupported".into(),
            message: "Unknown watch: crew".into(),
            details: None,
        },
    });
    assert_eq!(
        s.crew.hire_blocked().as_deref(),
        Some("Crew isn't available on your computer: Unknown watch: crew")
    );
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-unavailable"), "Today names the reason");
    let mut s = rt.state;
    s.crew.open_page(CrewPage::Member { id: "mia".into() });
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(
        present(&rt, "crew-unavailable"),
        "not Loading crew… forever"
    );
}

#[test]
fn the_empty_members_row_opens_the_hire_sheet() {
    let mut s = State::default();
    crate::crew::shell_scene(&mut s);
    s.crew.apply_watch(json!({"members":[]})).unwrap();
    let mut rt = runtime_with(s, (1280.0, 800.0));
    tap(&mut rt, "crew-zero-Hire someone");
    let editor = rt
        .state
        .crew_ui
        .editor
        .as_ref()
        .expect("the hire sheet is open");
    assert_eq!(editor.id, None);
}

#[test]
fn a_save_cut_off_by_a_closed_link_leaves_the_sheet_usable() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    s.save_crew_member(false);
    let call = s.session.sync.last_call();
    s.apply(Output::Reply {
        call,
        result: Err(WsError {
            code: crate::sync::CLOSED.into(),
            message: "socket closed".into(),
            details: None,
        }),
    });
    let editor = s.crew_ui.editor.as_ref().expect("the sheet stays open");
    assert!(!editor.saving);
    assert_eq!(
        editor.error.as_deref(),
        Some("The change may not have finished. It will show when the crew reloads.")
    );
}

#[test]
fn a_sheet_opened_from_a_truncated_role_never_sends_the_role() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    let member = json!([{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"}}]);
    s.crew
        .apply_watch(
            json!({"members": member, "roles": {"mia": "Help"}, "truncatedRoles": ["mia"]}),
        )
        .unwrap();
    s.edit_crew_member(Some("mia"));
    s.crew
        .apply_watch(json!({"members": member, "roles": {"mia": "Short role"}}))
        .unwrap();
    s.crew_ui.editor.as_mut().unwrap().role = rune::TextEdit::new("Help with everything.");
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s).get("role"), None);
}

#[test]
fn today_names_an_unavailable_crew_even_with_activity_rows() {
    let mut s = State::default();
    crate::crew::shell_scene(&mut s);
    s.rail
        .live
        .activity
        .replace(json!({"sessions":{"chat-1":{"busy":true,"needsYou":true}}}))
        .unwrap();
    s.apply(Output::WatchRefused {
        watch: WsWatchName::Crew,
        scope: String::new(),
        error: WsError {
            code: "unsupported".into(),
            message: "Unknown watch: crew".into(),
            details: None,
        },
    });
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(
        present(&rt, "crew-today-needs-you"),
        "the activity rows stay"
    );
    assert!(present(&rt, "crew-unavailable"), "and the reason shows");
}
