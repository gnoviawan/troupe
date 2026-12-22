//! Deterministic member and hire scenes for the snapshot runner.
use crate::State;
use model::crew::{CrewPage, MemberChat};
use model::crew_face::{Face, FaceState};
use serde_json::json;

pub fn members_scene(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    s.crew.apply_watch(json!({
        "members": [
            {"id":"mia","name":"Mia","avatar":"face2:1.3.0.0.4","title":"Customer chat","brain":{"agentId":"assistant"},"chatId":"crew-mia"},
            {"id":"leo","name":"Leo","avatar":"leo","title":"Inbox","brain":{"agentId":"assistant"},"paused":true}
        ],
        "roles":{"mia":"Help customers. Ask before sending replies."}
    })).expect("scene crew");
    s.rail
        .live
        .activity
        .replace(json!({"sessions":{"crew-mia":{"busy":true,"needsYou":true}}}))
        .expect("scene activity");
}

pub fn simple_scene(s: &mut State) {
    members_scene(s);
    // Host tool calls carry `toolCallId` and no duration; the view times what it sees settle.
    s.session.chat.acp.tool_calls.insert(
        "crew-mia".into(),
        [
            ("search", "Search customer orders", 0.5),
            ("label", "Label 3 emails as Customers", 0.6),
            ("draft", "Draft a reply to Pak Budi", 3.5),
        ]
        .into_iter()
        .map(|(id, title, at)| {
            serde_json::from_value(
                json!({"toolCallId":id,"title":title,"status":"completed","timestamp":at}),
            )
            .expect("scene tool")
        })
        .collect(),
    );
    s.crew.open_page(CrewPage::Member { id: "mia".into() });
    s.crew.member_chat = MemberChat::Open {
        member_id: "mia".into(),
        chat_id: "crew-mia".into(),
    };
    s.session.chat.loaded.insert("crew-mia".into());
    s.session.chat.acp.messages.insert("crew-mia".into(), [
        ("u", "user", "Please draft a reply to this customer."),
        ("t", "thought", "I should check the order details first."),
        ("a", "agent", "I checked the order: it shipped yesterday."),
        ("u2", "user", "Say sorry, and tell him his next order ships free."),
        ("a2", "agent", "Here is a draft. Would you like me to adjust the tone before you send it?")
    ].into_iter().enumerate().map(|(n,(id,role,words))| serde_json::from_value(json!({"id":id,"role":role,"blocks":[{"type":"text","text":words}],"streaming":false,"timestamp":n as f64})).expect("scene message")).collect());
}

pub fn detailed_scene(s: &mut State) {
    simple_scene(s);
    s.crew.detailed = true;
}
pub fn phone_scene(s: &mut State) {
    simple_scene(s);
}
pub fn hire_scene(s: &mut State) {
    members_scene(s);
    s.session
        .composer
        .agents
        .push(crate::composer::AgentConfig {
            id: "assistant".into(),
            name: "Assistant".into(),
            raw: json!({"id":"assistant","name":"Assistant"}),
        });
    s.edit_crew_member(None);
    s.crew_job("Writer");
    if let Some(e) = &mut s.crew_ui.editor {
        e.name = rune::TextEdit::new("Sari");
        e.face = Face::new(0, 0, 1, 0, 1);
    }
}

/// Six teammates, one of each character, all acting out `state` in the rail and on Today.
fn faces_scene(s: &mut State, state: FaceState) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    let faces = [
        ("Nina", "0.0.1.1.1"),
        ("Sari", "1.3.0.0.4"),
        ("Rani", "2.6.0.0.3"),
        ("Bagas", "3.1.0.2.0"),
        ("Oki", "4.2.1.0.2"),
        ("Tomo", "5.5.0.0.5"),
    ];
    let members: Vec<_> = faces
        .iter()
        .map(|(name, face)| {
            let id = name.to_lowercase();
            json!({"id": id, "name": name, "avatar": format!("face2:{face}"), "title": "Teammate", "brain": {"agentId": "assistant"}, "chatId": format!("crew-{id}")})
        })
        .collect();
    s.crew
        .apply_watch(json!({ "members": members }))
        .expect("scene crew");
    for (name, _) in faces {
        let chat = format!("crew-{}", name.to_lowercase());
        match state {
            FaceState::Idle => {}
            FaceState::Working => {
                s.rail
                    .live
                    .activity
                    .apply(json!({"sessionId": chat, "busy": true}))
                    .expect("scene activity");
            }
            // Far enough ahead that the happy moment outlasts the snapshot.
            FaceState::Done => {
                s.rail.live.turn_ended.insert(chat, Some(1e9));
            }
        }
    }
}

/// `--scene crew-faces-idle`.
pub fn faces_idle_scene(s: &mut State) {
    faces_scene(s, FaceState::Idle);
}

/// `--scene crew-faces-working`.
pub fn faces_working_scene(s: &mut State) {
    faces_scene(s, FaceState::Working);
}

/// `--scene crew-faces-done`.
pub fn faces_done_scene(s: &mut State) {
    faces_scene(s, FaceState::Done);
}

pub fn stopped_scene(s: &mut State) {
    simple_scene(s);
    let mut session = serde_json::from_value::<model::acp::types::Session>(json!({"id":"crew-mia","agentId":"assistant","status":"closed","title":null,"activeTurn":false,"openTurnId":null})).expect("scene session");
    session.status = model::acp::types::SessionStatus::Closed;
    session.last_error = Some(Some(
        "Resume failed: AcpTransportError: Resource not found".into(),
    ));
    s.session
        .chat
        .acp
        .sessions
        .insert("crew-mia".into(), session);
}
pub fn pause_scene(s: &mut State) {
    members_scene(s);
    s.crew_ui.pause_all = true;
}
pub fn paused_scene(s: &mut State) {
    members_scene(s);
    s.crew.paused_until = Some(crate::ids::now_ms() as u64 + 86_400_000);
}
pub fn about_scene(s: &mut State) {
    simple_scene(s);
    s.open_crew_about("mia");
}
pub fn let_go_scene(s: &mut State) {
    about_scene(s);
    super::routine_scenes::some_routines(s);
    s.crew_ui.let_go = Some("mia".into());
}
/// The member is replying: the transcript ends in the working row.
pub fn working_scene(s: &mut State) {
    simple_scene(s);
    let session = serde_json::from_value::<model::acp::types::Session>(json!({"id":"crew-mia","agentId":"assistant","status":"active","title":null,"activeTurn":true,"openTurnId":"turn-1"})).expect("scene session");
    s.session
        .chat
        .acp
        .sessions
        .insert("crew-mia".into(), session);
}
pub fn switch_scene(s: &mut State) {
    members_scene(s);
    s.overlays.open(super::SWITCH_MENU);
}
pub fn first_scene(s: &mut State) {
    members_scene(s);
    s.rail.live.activity.sessions.clear();
}

/// Code with the shared member rows above Projects.
pub fn code_expanded_scene(s: &mut State) {
    members_scene(s);
    s.crew.mode = model::crew::WorkspaceMode::Code;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
}

pub fn code_collapsed_scene(s: &mut State) {
    code_expanded_scene(s);
    s.crew.code_rail_collapsed = true;
}
