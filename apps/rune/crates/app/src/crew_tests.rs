//! Crew shell: mode switch, place memory, Today rows, and a chat drawn outside the Code tabs.

use client::ws::Output;
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_with, showing_alpha};

fn seeded(activity: Value) -> State {
    let mut s = connected();
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    s.apply(Output::Reply {
        call: 6,
        result: Ok(Some(json!([
            { "sessionId": "chat-needs", "projectId": "p-a", "title": "Invoice reply", "createdAt": 2.0, "lastActivityAt": 2.0 },
            { "sessionId": "chat-work", "projectId": "p-a", "title": "Stock update", "createdAt": 1.0, "lastActivityAt": 1.0 }
        ]))),
    });
    s.apply(Output::WatchState {
        watch: WsWatchName::ChatActivity,
        scope: String::new(),
        state: json!({ "sessions": activity }),
    });
    s
}

fn last_code_tab(s: &State) -> Option<String> {
    let pane = &s.session.workspace.tree().active_pane_id;
    let leaf = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .find(|l| &l.id == pane)?;
    leaf.active_tab_id.clone()
}

#[test]
fn switching_workspace_keeps_each_place() {
    let mut s = seeded(json!({}));
    s.open_file("/w/alpha/src/main.rs");
    let code_tab = last_code_tab(&s);
    assert!(code_tab.is_some(), "Code has a tab to remember");
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    assert!(s.in_crew());
    s.open_crew_chat("chat-needs");
    assert_eq!(s.crew.open_chat(), Some("chat-needs"));
    s.switch_workspace(model::crew::WorkspaceMode::Code);
    assert!(!s.in_crew());
    assert_eq!(last_code_tab(&s), code_tab);
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    assert_eq!(s.crew.open_chat(), Some("chat-needs"));
}

#[test]
fn a_projects_chats_are_not_on_today() {
    let mut s = seeded(json!({
        "chat-needs": { "busy": true, "needsYou": true, "unread": false, "turnEnd": null, "projectId": "p-a" },
        "chat-work": { "busy": true, "needsYou": false, "unread": false, "turnEnd": null, "projectId": "p-a" }
    }));
    s.crew.apply_watch(json!({"members": [{"id": "mia", "name": "Mia"}]})).expect("a crew");
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    let rt = runtime_with(s, (1280.0, 800.0));
    for key in ["crew-nav-Today-count", "crew-waiting", "crew-today-working-now"] {
        assert!(!present(&rt, key), "{key}");
    }
}

#[test]
fn a_crew_chat_is_an_open_chat_without_a_code_tab() {
    let mut s = seeded(json!({}));
    let before = s.open_chat_tabs();
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    s.open_crew_chat("chat-needs");
    let open = s.open_chat_tabs();
    assert!(open.iter().any(|id| id == "chat-needs"), "{open:?}");
    assert_eq!(before.iter().filter(|id| *id == "chat-needs").count(), 0);
    let code_tabs: Vec<_> = model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect();
    assert!(
        !code_tabs.iter().any(|id| id == "chat-needs"),
        "Crew must not add a Code tab: {code_tabs:?}"
    );
}

#[test]
fn an_empty_crew_is_said_once_the_host_has_answered() {
    let mut s = seeded(json!({}));
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "crew-today"), "Today is the Crew main pane");
    assert!(!present(&rt, "crew-today-zero"), "nobody knows yet who works here");
    rt.update(|s, _| s.crew.apply_watch(json!({"members": []})).expect("a crew"));
    rt.frame(0.1);
    assert!(present(&rt, "crew-zero-send"), "the way to hire is on screen");
}

#[test]
fn the_crew_place_watch_does_not_reserve_a_call_id() {
    let s = connected();
    assert!(s.session.sync.pending.keys().all(|id| *id < 100));
    assert!(s.session.sync.sent.iter().any(|c| matches!(c, client::ws::Command::Watch { watch: WsWatchName::Store, scope } if scope.ends_with("/crew/workspace"))));
    let s = showing_alpha();
    assert!(matches!(
        s.session.sync.pending.get(&8),
        Some(crate::sync::Pending::ReadWorkspace(_))
    ));
}

#[test]
fn crew_phone_today_uses_the_crew_shell() {
    let mut s = seeded(json!({}));
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    let rt = runtime_with(s, (390.0, 844.0));
    assert!(rt.state.in_crew());
    assert!(
        present(&rt, "crew-phone"),
        "phone width uses the Crew phone shell"
    );
}

#[test]
fn crew_state_and_delta_replace_the_authoritative_view() {
    let mut s = connected();
    s.apply(Output::WatchState { watch: WsWatchName::Crew, scope: String::new(), state: json!({"members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"a"}}],"roles":{"mia":"Help"}}) });
    assert_eq!(s.crew.members.len(), 1);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: String::new(),
        delta: json!({"members":[],"readOnly":true,"readOnlyReason":"Newer schema"}),
    });
    assert!(s.crew.members.is_empty() && s.crew.read_only);
    s.edit_crew_member(None);
    assert!(s.crew_ui.editor.is_none());
}

#[test]
fn member_open_chat_reply_resolves_only_the_selected_members_home() {
    let mut s = connected();
    s.open_crew_member("mia");
    let call = s.session.sync.last_call();
    assert!(matches!(
        s.crew.member_chat,
        model::crew::MemberChat::Opening { .. }
    ));
    s.apply(Output::Reply {
        call,
        result: Ok(Some(json!({"memberId":"mia","chatId":"home-mia"}))),
    });
    assert_eq!(s.crew.open_chat(), Some("home-mia"));
}

#[test]
fn member_and_hire_scenes_render_on_desktop_and_phone() {
    for (scene, key, size) in [
        (
            crate::crew::members_scene as fn(&mut State),
            "crew-member-mia",
            (1280.0, 800.0),
        ),
        (
            crate::crew::simple_scene,
            "crew-member-chat",
            (1280.0, 800.0),
        ),
        (crate::crew::detailed_scene, "crew-mode/1", (1280.0, 800.0)),
        (crate::crew::hire_scene, "crew-hire-dialog", (1280.0, 800.0)),
        (crate::crew::phone_scene, "crew-member-back", (390.0, 844.0)),
    ] {
        let mut s = State::default();
        scene(&mut s);
        let rt = runtime_with(s, size);
        assert!(present(&rt, key), "missing {key}");
    }
}

fn refuse_hire(s: &mut State, message: &str) {
    let call = s.session.sync.last_call();
    let error = troupe_protocol::ws::WsError { code: "VALIDATION_ERROR".into(), message: message.into(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });
}

#[test]
fn a_name_somebody_had_before_is_hired_under_the_id_the_host_offers() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    s.save_crew_member(false);
    let first = last_upsert(&s);
    refuse_hire(&mut s, "sari was let go and its chat or folder still uses that id; hire as sari-2");
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert!(e.saving && e.error.is_none(), "it goes out again and nothing is said");
    let again = last_upsert(&s);
    assert_eq!(again["member"]["id"], "sari-2");
    assert_eq!((&again["member"]["name"], &again["role"]), (&first["member"]["name"], &first["role"]));

    // Only once: a host that refuses its own offer is told to the user, in words.
    let sent = s.session.sync.last_call();
    refuse_hire(&mut s, "sari-2 was let go; hire as sari-3");
    assert_eq!(s.session.sync.last_call(), sent);
    let e = s.crew_ui.editor.as_ref().expect("the form");
    assert!(!e.saving);
    assert_eq!(e.error.as_deref(), Some("Sari couldn't be hired. Try again."));
}

#[test]
fn a_name_already_on_the_crew_gets_an_id_of_its_own() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    s.crew_ui.editor.as_mut().expect("the form").name = rune::TextEdit::new("Mia");
    s.save_crew_member(false);
    let member = &last_upsert(&s)["member"];
    assert_eq!((&member["id"], &member["name"]), (&json!("mia-2"), &json!("Mia")));
}

#[test]
fn letting_go_is_a_ledgered_command_and_read_only_blocks_it() {
    let mut s = connected();
    crate::crew::members_scene(&mut s);
    s.crew_ui.let_go = Some("mia".into());
    s.let_go_crew_member();
    assert!(s.session.sync.sent.iter().any(|c| matches!(
        c,
        client::ws::Command::Call {
            kind: troupe_protocol::ws::WsRequestType::CrewMemberLetGo,
            ledgered: true,
            ..
        }
    )));
    let before = s.session.sync.last_call();
    s.crew.read_only = true;
    s.crew_ui.let_go = Some("leo".into());
    s.let_go_crew_member();
    assert_eq!(s.session.sync.last_call(), before);
}

#[test]
fn device_place_watch_uses_authenticated_partition_and_restores_detail_choice() {
    let mut s = State::default();
    s.begin();
    assert!(!s.session.sync.sent.iter().any(|c| matches!(c, client::ws::Command::Watch { watch:WsWatchName::Store, scope } if scope.ends_with("/crew/workspace"))));
    s.apply(Output::Authenticated(client::ws::AuthenticatedReply {
        device: Some(troupe_protocol::ws::AuthDevice {
            id: "signed-device".into(),
            approval: troupe_protocol::ws::DeviceApproval::Approved,
            access: troupe_protocol::ws::DeviceAccess::FullControl,
        }),
        ..Default::default()
    }));
    s.apply(Output::Status(client::link::Status::Live));
    assert!(s.session.sync.sent.iter().any(|c| matches!(c, client::ws::Command::Watch { watch:WsWatchName::Store, scope } if scope == "device/signed-device/crew/workspace")));
    s.apply(Output::WatchState { watch:WsWatchName::Store, scope:"device/signed-device/crew/workspace".into(), state:json!({"exists":true,"value":{"_version":1,"data":{"mode":"crew","crewPage":"today","detailed":true}}}) });
    assert!(s.in_crew());
    assert!(s.crew.detailed);
    s.open_crew_chat("another");
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Store,
        scope: "device/signed-device/crew/workspace".into(),
        delta: json!({"exists":true,"value":{"data":{"mode":"code"},"_version":1}}),
    });
    assert_eq!(s.crew.open_chat(), Some("another"));
}

#[test]
fn reselecting_a_member_while_opening_navigates_without_a_duplicate_request() {
    let mut s = connected();
    s.open_crew_member("mia");
    s.open_crew_page(model::crew::CrewPage::Today);
    s.open_crew_member("mia");
    assert!(matches!(&s.crew.crew_page, model::crew::CrewPage::Member { id } if id == "mia"));
    assert_eq!(
        s.session
            .sync
            .sent
            .iter()
            .filter(|c| matches!(
                c,
                client::ws::Command::Call {
                    kind: troupe_protocol::ws::WsRequestType::CrewMemberOpenChat,
                    ..
                }
            ))
            .count(),
        1
    );
}

#[test]
fn restoring_a_member_place_preserves_code_mode_in_either_watch_order() {
    for crew_first in [true, false] {
        let mut s = connected();
        let member = json!({"members":[{"id":"mia","name":"Mia","title":"Care","brain":{"agentId":"assistant"}}]});
        let record = model::crew::Record {
            mode: model::crew::WorkspaceMode::Code,
            crew_page: model::crew::CrewPage::Member { id: "mia".into() },
            last_code_tab: None,
            detailed: false,
            code_rail_collapsed: false,
            group_panel_closed: false,
            last_member: None,
            group_tabs: Default::default(),
        };
        let place = Output::WatchState {
            watch: WsWatchName::Store,
            scope: s.device_key(model::crew::KEY),
            state: json!({"exists":true,"value":model::persistence::stored(serde_json::to_value(record).unwrap())}),
        };
        let crew = Output::WatchState {
            watch: WsWatchName::Crew,
            scope: String::new(),
            state: member,
        };
        if crew_first {
            s.apply(crew);
            s.apply(place);
        } else {
            s.apply(place);
            s.apply(crew);
        }
        assert_eq!(s.crew.mode, model::crew::WorkspaceMode::Code);
        assert!(matches!(s.crew.member_chat, model::crew::MemberChat::Idle));
        s.switch_workspace(model::crew::WorkspaceMode::Crew);
        assert!(matches!(
            s.crew.member_chat,
            model::crew::MemberChat::Opening { .. }
        ));
    }
}

#[test]
fn returning_to_crew_after_a_remembered_member_was_removed_opens_today() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.open_crew_member("mia");
    s.switch_workspace(model::crew::WorkspaceMode::Code);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Crew,
        scope: String::new(),
        delta: json!({"members":[]}),
    });
    assert_eq!(s.crew.mode, model::crew::WorkspaceMode::Code);
    let before = s
        .session
        .sync
        .sent
        .iter()
        .filter(|c| {
            matches!(
                c,
                client::ws::Command::Call {
                    kind: troupe_protocol::ws::WsRequestType::CrewMemberOpenChat,
                    ..
                }
            )
        })
        .count();
    s.switch_workspace(model::crew::WorkspaceMode::Crew);
    assert_eq!(s.crew.crew_page, model::crew::CrewPage::Today);
    assert_eq!(
        s.session
            .sync
            .sent
            .iter()
            .filter(|c| matches!(
                c,
                client::ws::Command::Call {
                    kind: troupe_protocol::ws::WsRequestType::CrewMemberOpenChat,
                    ..
                }
            ))
            .count(),
        before
    );
}

#[test]
fn hire_job_prefills_role_title_and_face_and_sends_avatar() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    s.crew_job("Writer");
    let e = s.crew_ui.editor.as_ref().unwrap();
    assert_eq!(e.title.text, "Writer");
    // The Writer's own face is Mia's here, so the new one wears the next colour.
    assert_eq!(e.face, model::crew_face::Face::new(1, 4, 0, 0, 4));
    assert!(e.role.text.contains("captions"));
    s.save_crew_member(false);
    assert_eq!(last_upsert(&s)["member"]["avatar"], "face2:1.4.0.0.4");
}

#[test]
fn a_face_the_user_picked_stays_when_they_pick_a_job() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    s.edit_crew_member(None);
    // Mia's own face, on purpose.
    let mia = model::crew_face::Face::new(1, 3, 0, 0, 4);
    for part in model::crew_face::Part::ALL {
        s.set_crew_face(part, mia.get(part));
    }
    s.crew_job("Researcher");
    assert_eq!(s.crew_ui.editor.as_ref().unwrap().face, mia);
}

#[test]
fn a_hire_gives_up_a_face_someone_took_meanwhile_unless_the_user_picked_it() {
    for picked in [false, true] {
        let mut s = State::default();
        crate::crew::hire_scene(&mut s);
        s.edit_crew_member(None);
        s.crew_ui.editor.as_mut().unwrap().name = rune::TextEdit::new("Rani");
        s.crew_job("Writer");
        let face = s.crew_ui.editor.as_ref().unwrap().face;
        if picked {
            s.set_crew_face(model::crew_face::Part::Kind, face.kind);
        }
        s.crew.members[0].rest.insert("avatar".into(), json!(face.encode()));
        s.save_crew_member(false);
        let sent = last_upsert(&s)["member"]["avatar"].as_str().and_then(model::crew_face::Face::parse).unwrap();
        assert_eq!((sent.kind, sent.tone) == (face.kind, face.tone), picked);
    }
}

fn last_upsert(s: &State) -> Value {
    s.session
        .sync
        .sent
        .iter()
        .rev()
        .find_map(|c| match c {
            client::ws::Command::Call {
                kind: troupe_protocol::ws::WsRequestType::CrewMemberUpsert,
                payload,
                ..
            } => Some(payload.clone()),
            _ => None,
        })
        .expect("an upsert")
}

#[test]
fn hiring_prefers_claude_over_the_first_config() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    s.session
        .composer
        .agents
        .push(crate::composer::AgentConfig {
            id: "claude".into(),
            name: "Claude".into(),
            raw: json!({"id":"claude","command":"claude"}),
        });
    s.edit_crew_member(None);
    assert_eq!(s.crew_ui.editor.as_ref().unwrap().agent, "claude");
}

#[test]
fn member_composer_keeps_folder_and_hides_code_context() {
    let mut s = State::default();
    crate::crew::simple_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-member-folder"));
    assert!(!present(&rt, "composer-chat-crew-mia-connectors"));
    let words: Vec<_> = rt
        .elements()
        .iter()
        .filter_map(|e| e.text.clone())
        .collect();
    assert!(
        !words
            .iter()
            .any(|text| text.contains("Current checkout") || text == "Connectors")
    );
}

#[test]
fn a_busy_empty_member_chat_shows_the_working_row_not_the_start_prompt() {
    let mut s = State::default();
    crate::crew::working_scene(&mut s);
    s.session.chat.acp.messages.insert("crew-mia".into(), Vec::new());
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-working-crew-mia"));
    assert!(
        !rt.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .any(|text| text.contains("Message Mia to get started")),
        "the empty prompt never sits beside the working row"
    );
}

#[test]
fn stopped_member_uses_friendly_copy() {
    let mut s = State::default();
    crate::crew::stopped_scene(&mut s);
    let rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "chat-stopped-crew-mia"));
    assert!(
        rt.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .any(|text| text.contains("Your conversation is safe"))
    );
    assert!(
        !rt.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .any(|text| text.contains("AcpTransportError"))
    );
}

#[test]
fn the_face_picker_opens_from_the_face_and_changes_the_saved_face() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    let mut rt = runtime_with(s, (1440.0, 900.0));
    assert!(present(&rt, "crew-face-preview"));
    assert!(
        !present(&rt, "crew-face-picker"),
        "the choices do not keep the closed form tall"
    );
    crate::tests::tap(&mut rt, "crew-face-preview");
    assert!(present(&rt, "crew-face-picker"));
    rt.pointer_down(700.0, 820.0);
    rt.pointer_up(700.0, 820.0);
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!present(&rt, "crew-face-picker"), "a press outside closes the picker");
    crate::tests::tap(&mut rt, "crew-face-preview");
    assert!(present(&rt, "crew-face-picker"));
    crate::tests::tap(&mut rt, "crew-face-preview");
    assert!(!present(&rt, "crew-face-picker"), "pressing the face again closes the picker");
    crate::tests::tap(&mut rt, "crew-face-preview");
    assert!(present(&rt, "crew-face-picker"));
    crate::tests::tap(&mut rt, "crew-face-character-4");
    crate::tests::tap(&mut rt, "crew-face-color-6");
    crate::tests::tap(&mut rt, "crew-face-expression-2");
    crate::tests::tap(&mut rt, "crew-face-markings-1");
    crate::tests::tap(&mut rt, "crew-face-accessory-5");
    assert_eq!(
        rt.state.crew_ui.editor.as_ref().unwrap().face,
        model::crew_face::Face::new(4, 6, 2, 1, 5)
    );
    assert_eq!(
        rt.state.crew_ui.face_taps, 3,
        "each opening plays the loved reaction"
    );
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(!present(&rt, "crew-face-picker"), "Escape closes the picker");
    rt.state.save_crew_member(false);
    assert_eq!(
        last_upsert(&rt.state)["member"]["avatar"],
        "face2:4.6.2.1.5"
    );
}

#[test]
fn shuffle_and_a_new_hire_pick_fresh_faces() {
    let mut s = State::default();
    crate::crew::hire_scene(&mut s);
    let before = s.crew_ui.editor.as_ref().unwrap().face;
    s.shuffle_crew_face();
    let after = s.crew_ui.editor.as_ref().unwrap().face;
    assert_ne!(after.kind, before.kind);
    assert_ne!(after.tone, before.tone);
    let hires: std::collections::HashSet<_> = (0..12)
        .map(|_| {
            s.edit_crew_member(None);
            s.crew_ui.editor.as_ref().unwrap().face
        })
        .collect();
    assert!(hires.len() > 1, "every new hire starts random");
}

#[test]
fn editing_keeps_the_saved_avatar_unless_the_face_changes() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(Some("leo"));
    let legacy = model::crew_face::Face::of_member("leo", Some("leo"));
    assert_eq!(s.crew_ui.editor.as_ref().unwrap().face, legacy);
    s.save_crew_member(false);
    assert_eq!(
        last_upsert(&s)["member"]["avatar"],
        "leo",
        "an untouched face keeps the host's value"
    );
    s.crew_ui.mutation_pending = false;
    s.edit_crew_member(Some("leo"));
    s.set_crew_face(model::crew_face::Part::Gear, (legacy.gear + 1) % 6);
    s.save_crew_member(false);
    assert_eq!(
        last_upsert(&s)["member"]["avatar"],
        legacy
            .with(model::crew_face::Part::Gear, u64::from(legacy.gear + 1))
            .encode()
    );
}

#[test]
fn a_member_face_follows_its_home_chat() {
    use model::crew_face::FaceState;
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.rail.live.activity.sessions.clear();
    assert_eq!(s.crew_face_state(Some("crew-mia")), FaceState::Idle);
    s.chat_activity_watched(None, Some(json!({"sessionId": "crew-mia", "busy": true})));
    assert_eq!(s.crew_face_state(Some("crew-mia")), FaceState::Working);
    s.chat_activity_watched(None, Some(json!({"sessionId": "crew-mia", "unread": true})));
    assert_eq!(s.crew_face_state(Some("crew-mia")), FaceState::Done);
    let (_, wake) = s.rail_live_tick(10.0);
    assert_eq!(wake, Some(10.0 + model::crew_face::DONE_SECS));
    assert_eq!(s.crew_face_state(Some("crew-mia")), FaceState::Done);
    assert_eq!(s.rail_live_tick(13.9), (false, Some(14.0)));
    assert_eq!(
        s.rail_live_tick(14.0),
        (true, None),
        "the happy moment ends"
    );
    assert_eq!(s.crew_face_state(Some("crew-mia")), FaceState::Idle);
    assert_eq!(s.crew_face_state(None), FaceState::Idle);
}

#[test]
fn face_scenes_draw_six_teammates_in_each_state() {
    use model::crew_face::FaceState;
    for (scene, state) in [
        (
            crate::crew::faces_idle_scene as fn(&mut State),
            FaceState::Idle,
        ),
        (crate::crew::faces_working_scene, FaceState::Working),
        (crate::crew::faces_done_scene, FaceState::Done),
    ] {
        let mut s = State::default();
        scene(&mut s);
        assert_eq!(s.crew.members.len(), 6);
        let kinds: std::collections::HashSet<_> = s
            .crew
            .members
            .iter()
            .map(|m| {
                assert_eq!(s.crew_face_state(m.chat_id.as_deref()), state);
                model::crew_face::Face::of_member(
                    &m.id,
                    m.rest.get("avatar").and_then(Value::as_str),
                )
                .kind
            })
            .collect();
        assert_eq!(kinds.len(), 6, "one of each character");
        let rt = runtime_with(s, (1440.0, 900.0));
        assert!(present(&rt, "crew-member-nina"));
    }
}

#[test]
fn an_agent_list_arriving_after_hire_opens_sets_the_default() {
    let mut s = State::default();
    crate::crew::members_scene(&mut s);
    s.edit_crew_member(None);
    assert_eq!(s.crew_ui.editor.as_ref().unwrap().agent, "");
    s.agents_edited(Some(
        json!([{"id":"other","name":"Other"},{"id":"claude","name":"Claude"}]),
    ));
    assert_eq!(s.crew_ui.editor.as_ref().unwrap().agent, "claude");
}
