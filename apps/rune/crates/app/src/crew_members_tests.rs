//! Member edits send only what changed; a reconnect keeps this device's place; a host
//! without Crew says so instead of loading forever.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use crate::State;
use crate::tests::{connected, present, runtime_with, tap, tap_settled};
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
        s.crew_ui.editor.as_mut().unwrap().model = "custom-model".into();
    });
    tap(&mut rt, "crew-runs-on");
    tap(&mut rt, "crew-runs-on-menu-item0");
    assert_eq!(
        rt.state.crew_ui.editor.as_ref().unwrap().model,
        "custom-model",
        "the unchanged agent keeps its model"
    );
    rt.state
        .crew_ui
        .editor
        .as_mut()
        .unwrap()
        .pick_agent("other-agent");
    assert_eq!(rt.state.crew_ui.editor.as_ref().unwrap().model, "");
}

#[test]
fn a_role_at_the_host_byte_limit_saves() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    let role = "r".repeat(model::crew::MAX_ROLE_BYTES);
    s.crew_ui.editor.as_mut().unwrap().role = rune::TextEdit::new(&role);
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s)["role"], json!(role));
}

#[test]
fn over_limit_role_input_clips_at_a_whole_character() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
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
    crate::crew::hire_scene(&mut s);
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
fn an_edit_of_the_name_writes_nothing_else() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("mia"));
    let e = s.crew_ui.editor.as_mut().unwrap();
    e.name = rune::TextEdit::new("Mia Chen");
    e.title = rune::TextEdit::new("Support lead");
    // Their AI changed on another device meanwhile.
    s.crew.members[0].rest.insert("brain".into(), json!({"agentId": "other", "model": "large"}));
    s.save_crew_member(false);
    let sent = last_upsert(&s);
    assert_eq!((&sent["member"]["name"], &sent["member"]["title"]), (&json!("Mia Chen"), &json!("Support lead")));
    assert_eq!(sent["member"]["brain"], json!({"agentId": "other", "model": "large"}));
    assert_eq!(sent.get("role"), None);
}

#[test]
fn an_edit_of_what_they_think_with_leaves_the_name_alone() {
    let mut s = State::default();
    crate::crew::edit_brain_scene(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "crew-hire-name"));
    tap_settled(&mut rt, "crew-hire-model");
    tap_settled(&mut rt, "crew-hire-model-menu-item2");
    tap(&mut rt, "crew-hire-save");
    let sent = last_upsert(&rt.state);
    assert_eq!((&sent["member"]["name"], &sent["member"]["brain"]["model"]), (&json!("Mia"), &json!("small")));
}

#[test]
fn a_hire_with_no_word_on_the_work_starts_from_the_job() {
    let mut s = State::default();
    crate::crew::hire_form_scene(&mut s);
    let e = s.crew_ui.editor.as_mut().unwrap();
    e.name = rune::TextEdit::new("Ana");
    e.title = rune::TextEdit::new("Florist");
    e.agent = "assistant".into();
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s)["role"], json!(model::crew_first_run::custom_role("Florist")));
}

#[test]
fn nobody_is_hired_without_a_name() {
    let mut s = State::default();
    crate::crew::hire_form_scene(&mut s);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    let save = |rt: &rune::Runtime<State>| rt.elements().iter().find(|e| e.key.as_deref() == Some("crew-hire-save")).map(|e| e.disabled);
    assert_eq!(save(&rt), Some(true));
    // Enter in the empty field says why.
    rt.update(|s, _| s.save_crew_member(false));
    rt.frame(0.016);
    assert_eq!(rt.state.crew_ui.editor.as_ref().unwrap().error.as_deref(), Some("Give them a name."));
    rt.update(|s, _| s.crew_ui.editor.as_mut().unwrap().name = rune::TextEdit::new("Ana"));
    rt.frame(0.032);
    assert_eq!(save(&rt), Some(false));
}

fn says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

#[test]
fn a_phone_picks_a_job_and_then_shows_the_whole_form() {
    let mut s = State::default();
    crate::crew::hire_jobs_scene(&mut s);
    let mut rt = runtime_with(s, (390.0, 844.0));
    assert!(says(&rt, "Hire someone") && !present(&rt, "crew-hire-name"));
    tap(&mut rt, "crew-job-Writer");
    assert!(says(&rt, "Writer") && !present(&rt, "crew-job-Orders"), "the list has gone");
    let rect = |rt: &rune::Runtime<State>, key: &str| {
        let found = rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
        found.unwrap_or_else(|| panic!("{key} is on the page"))
    };
    let name = rect(&rt, "crew-hire-name");
    assert!(name[3] >= 44.0 && name[1] + name[3] < 400.0, "the name field is there to press: {name:?}");
    for key in ["crew-hire-title", "crew-hire-role", "crew-runs-on"] {
        assert!(rect(&rt, key)[3] >= 44.0, "{key}");
    }
    assert!(present(&rt, "crew-hire-apps"));
    let save = rect(&rt, "crew-hire-save");
    assert!(save[3] >= 44.0 && save[1] + save[3] <= 844.0, "Hire stays on screen: {save:?}");

    rt.update(|s, _| s.crew_ui.editor.as_mut().unwrap().name = rune::TextEdit::new("Rani"));
    rt.frame(0.1);
    tap(&mut rt, "crew-phone-hire-back");
    assert!(present(&rt, "crew-job-Orders"));
    tap(&mut rt, "crew-job-Orders");
    assert!(says(&rt, "Hire Rani"), "what was typed stays");
    assert_eq!(rt.state.crew_ui.editor.as_ref().unwrap().title.text, "Orders");
}

#[test]
fn a_card_and_the_form_show_the_same_face() {
    let mut s = State::default();
    crate::crew::hire_jobs_scene(&mut s);
    let taken = s.faces_in_use();
    for (job, face, _) in model::crew::JOBS {
        s.crew_job(job);
        assert_eq!(s.crew_ui.editor.as_ref().unwrap().face, face.free(&taken), "{job}");
    }
}

#[test]
fn every_job_is_on_screen_at_once() {
    for size in [(1440.0, 900.0), (390.0, 844.0)] {
        let mut s = State::default();
        crate::crew::hire_jobs_scene(&mut s);
        let rt = runtime_with(s, size);
        for (job, ..) in model::crew::JOBS {
            let key = format!("crew-job-{job}");
            let card = rt.elements().iter().find(|e| e.key.as_deref() == Some(key.as_str())).map(|e| e.rect).expect("a card");
            assert!(card[1] + card[3] <= size.1, "{job} ends at {} of {}", card[1] + card[3], size.1);
        }
    }
}

#[test]
fn a_member_with_a_long_role_can_still_be_renamed() {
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
    s.crew.enter(CrewPage::Today);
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
fn a_half_filled_hire_in_crew_outlives_a_reconnect() {
    let half = || {
        let mut s = connected();
        crate::crew::hire_scene(&mut s);
        s.crew_job("Custom");
        let e = s.crew_ui.editor.as_mut().expect("the form");
        assert!(!e.in_code);
        e.title = rune::TextEdit::new("Packs the orders");
        e.role = rune::TextEdit::new("Pack before noon.");
        e.apps = vec!["mail".into()];
        s
    };
    let back = |s: &mut State, ids: &[&str]| {
        s.begin();
        s.apply(Output::Status(client::link::Status::Live));
        let members: Vec<_> = ids.iter().map(|id| json!({"id": id, "name": id, "brain": {"agentId": "assistant"}})).collect();
        s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: json!({ "members": members }) });
    };

    let mut s = half();
    back(&mut s, &["mia"]);
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-hire-name"), "the form is still on screen");
    let e = rt.state.crew_ui.editor.as_ref().expect("the form");
    assert_eq!((e.name.text.as_str(), e.title.text.as_str()), ("Sari", "Packs the orders"));
    assert_eq!((e.role.text.as_str(), e.apps.as_slice()), ("Pack before noon.", &["mail".to_owned()][..]));
    assert!(e.error.is_none());

    // Hire was pressed before the link went. The fresh crew says whether it landed.
    let mut s = half();
    s.save_crew_member(false);
    let first = last_upsert(&s)["member"]["id"].clone();
    back(&mut s, &["mia"]);
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert_eq!((e.saving, e.error.as_deref()), (false, Some("The connection dropped before Sari was hired.")));
    // Pressed again it is the same teammate for the computer, so it can't be two of them.
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s)["member"]["id"], first);
    assert!(s.crew_ui.editor.as_ref().is_some_and(|e| e.saving && e.error.is_none()));
    let mut s = half();
    s.save_crew_member(false);
    back(&mut s, &["mia", "sari"]);
    assert!(s.crew_ui.editor.is_none());
    assert_eq!(s.crew.crew_page, CrewPage::Member { id: "sari".into() }, "their page opens, as after any hire");
}

#[test]
fn a_form_that_changes_a_teammate_outlives_a_reconnect() {
    for brain in [false, true] {
        let mut s = connected();
        crate::crew::members_scene(&mut s);
        if brain {
            s.edit_crew_brain("mia");
        } else {
            s.edit_crew_member(Some("mia"));
        }
        let e = s.crew_ui.editor.as_mut().expect("the form");
        e.name = rune::TextEdit::new("Mia Chen");
        e.model = "opus".into();
        s.begin();
        s.apply(Output::Status(client::link::Status::Live));
        let mia = json!({"id": "mia", "name": "Mia", "brain": {"agentId": "assistant"}});
        s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: json!({ "members": [mia] }) });
        let e = s.crew_ui.editor.as_ref().expect("the form is still open");
        assert_eq!((e.id.as_deref(), e.brain), (Some("mia"), brain));
        assert_eq!((e.name.text.as_str(), e.model.as_str()), ("Mia Chen", "opus"));
        assert!(e.error.is_none());
        s.save_crew_member(false);
        let saved = last_upsert(&s);
        let brains = if brain { json!("opus") } else { Value::Null };
        assert_eq!((&saved["member"]["name"], &saved["member"]["brain"]["model"]), (&json!(if brain { "Mia" } else { "Mia Chen" }), &brains));
    }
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
        !titles.iter().any(|t| t.contains("let go")),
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
        Some("Your computer has an older Troupe. Update it to use Crew.")
    );
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-how-to-update"), "Today says what to do");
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
        Some("The connection dropped. If Sari is in your crew, the hire worked.")
    );
}

#[test]
fn today_names_an_unavailable_crew() {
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
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-unavailable"));
}
