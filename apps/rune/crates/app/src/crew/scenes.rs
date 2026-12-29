//! Deterministic member and hire scenes for the snapshot runner.
use crate::State;
use model::crew::{CrewPage, MemberChat};
use model::crew_face::FaceState;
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
    s.crew.enter(CrewPage::Member { id: "mia".into() });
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

/// `--scene crew-member-window-buttons`: the same chat with the window's own buttons over its bar,
/// as Windows draws them.
pub fn member_window_buttons_scene(s: &mut State) {
    simple_scene(s);
    s.draws_caption = true;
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
    }
}

/// `--scene crew-hire-light`: the same in light mode.
pub fn hire_light_scene(s: &mut State) {
    hire_scene(s);
    s.dark = false;
}

/// `--scene crew-hire-jobs`: nobody is picked yet, and Code has profiles to copy.
pub fn hire_jobs_scene(s: &mut State) {
    members_scene(s);
    super::code_scenes::profiles(s);
    s.edit_crew_member(None);
}

/// `--scene crew-hire-form`: a job of the user's own, still to be written.
pub fn hire_form_scene(s: &mut State) {
    hire_jobs_scene(s);
    s.crew_job("Custom");
}

/// `--scene crew-hire-refused`: the host would not take Sari.
pub fn hire_refused_scene(s: &mut State) {
    hire_scene(s);
    if let Some(e) = &mut s.crew_ui.editor {
        e.error = Some("Sari couldn't be hired. Try again.".into());
    }
}

/// `--scene crew-hire-throw-away`: Escape on a form with Sari in it.
pub fn hire_throw_away_scene(s: &mut State) {
    hire_scene(s);
    s.leave_hire();
}

/// `--scene crew-hire-instead`: Orders was pressed on the empty Today while Sari's form was kept.
pub fn hire_instead_scene(s: &mut State) {
    hire_scene(s);
    s.crew.members.clear();
    s.open_crew_page(CrewPage::Today);
    s.hire_for("Orders");
}

/// The one AI is Claude, and nobody is signed in to it.
pub(super) fn claude_signed_out(s: &mut State) {
    s.session.composer.agents = vec![crate::composer::AgentConfig {
        id: "acp-registry:claude-acp".into(),
        name: "Claude Agent".into(),
        raw: json!({"id":"acp-registry:claude-acp","name":"Claude Agent"}),
    }];
    s.account_group_mut(model::settings::accounts::Provider::Claude).snapshot =
        Some(json!({"defaultAccountId":"a1","accounts":[{"id":"a1","name":"Default","signedIn":false}]}));
}

/// `--scene crew-hire-signed-out`: the AI Sari would think with needs a sign-in.
pub fn hire_signed_out_scene(s: &mut State) {
    hire_scene(s);
    claude_signed_out(s);
    if let Some(e) = &mut s.crew_ui.editor {
        e.agent = "acp-registry:claude-acp".into();
    }
}

/// `--scene crew-hire-reconnected`: Hire was pressed, the link closed, and the crew that was read
/// after it has no Sari. What was typed is still there.
pub fn hire_reconnected_scene(s: &mut State) {
    hire_scene(s);
    if let Some(e) = &mut s.crew_ui.editor {
        (e.saving, e.sent) = (true, Some("sari".into()));
        e.link_lost();
        e.did_not_land();
    }
}

/// `--scene crew-edit-name`: Mia's name and face.
pub fn edit_name_scene(s: &mut State) {
    about_scene(s);
    s.edit_crew_member(Some("mia"));
}

/// `--scene crew-edit-brain`: what Mia thinks with, on an AI with two models.
pub fn edit_brain_scene(s: &mut State) {
    about_scene(s);
    s.session.composer.agents = vec![crate::composer::AgentConfig {
        id: "assistant".into(),
        name: "Assistant".into(),
        raw: json!({"id":"assistant","name":"Assistant"}),
    }];
    let models = json!([{"modelId": "large", "name": "Large"}, {"modelId": "small", "name": "Small"}]);
    s.session
        .chat
        .acp
        .agent_options_cache
        .insert("assistant".into(), json!({"models": {"availableModels": models, "currentModelId": "large"}}));
    s.edit_crew_brain("mia");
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

pub fn pause_scene(s: &mut State) {
    members_scene(s);
    super::today_scenes::a_week(s);
    s.crew_ui.pause_all = true;
    s.crew_ui.pause_for = super::pause::PauseFor::Monday;
}
pub fn paused_scene(s: &mut State) {
    members_scene(s);
    super::routine_scenes::mias_day(s);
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
    super::routine_scenes::mias_day(s);
}

/// Code with the shared member rows above Projects.
pub fn code_expanded_scene(s: &mut State) {
    if s.session.projects.store.projects.is_empty() {
        super::code_scenes::with_project(s);
    }
    members_scene(s);
    s.crew.mode = model::crew::WorkspaceMode::Code;
    s.crew.code_rail_collapsed = false;
    s.crew_ui.place_loaded = true;
}

pub fn code_collapsed_scene(s: &mut State) {
    code_expanded_scene(s);
    s.crew.code_rail_collapsed = true;
}

/// `--scene crew-settings-approvals`: Settings → Approvals as mockup 41 draws it.
pub fn approval_settings_scene(s: &mut State) {
    use model::crew_rules::{Support, always_asks, rules};
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    s.crew.apply_watch(json!({
        "members": [
            {"id":"leo","name":"Leo","avatar":"face2:0.0.1.1.1","title":"Inbox","brain":{"agentId":"assistant"}},
            {"id":"mia","name":"Mia","avatar":"face2:1.3.0.0.4","title":"Customer chat","brain":{"agentId":"assistant"}},
            {"id":"raka","name":"Raka","avatar":"face2:2.6.0.0.3","title":"Instagram","brain":{"agentId":"assistant"}},
            {"id":"bima","name":"Bima","avatar":"face2:3.1.0.2.0","title":"Bookkeeping","brain":{"agentId":"assistant"}}
        ]
    })).expect("scene crew");
    let day = 86_400_000;
    let now = crate::ids::now_ms() as u64;
    let host = s.session.device_id.clone();
    let device = |id: &str, name: &str| {
        serde_json::from_value(json!({
            "id": id, "name": name, "platform": "iOS", "firstSeen": now - 9 * day, "lastSeen": now,
            "access": "full-control", "approval": "approved", "revoked": false
        }))
        .expect("scene device")
    };
    s.first_run.remote_policy = Some("unrestricted".into());
    s.troupe_connect.notice_host_writes = Some(true);
    s.device_trust.list.devices = vec![device("dina", "Dina's iPhone"), device("kasir", "Kasir phone")];
    s.device_trust.list.has_loaded = true;
    let ui = &mut s.crew_ui.approval_settings;
    ui.rules = rules(&json!({"rules": [
        {"id":"r-leo","memberId":"leo","label":"Leo replies in existing customer threads","createdAt":now - 10 * day,"createdByDevice":"dina","uses":14,"enabled":true},
        {"id":"r-mia","memberId":"mia","label":"Mia answers stock and price questions","createdAt":now - 8 * day,"createdByDevice":host,"uses":63,"enabled":true},
        {"id":"r-raka","memberId":"raka","label":"Raka thanks people who comment","createdAt":now - 7 * day,"createdByDevice":null,"uses":22,"enabled":true},
        {"id":"r-bima","memberId":"bima","label":"Bima updates \"Penjualan 2026\"","createdAt":now - 12 * day,"createdByDevice":null,"uses":18,"enabled":true}
    ]})).expect("scene rules");
    ui.rules_support = Support::Yes;
    ui.always = always_asks(&json!([
        {"id":"payments","label":"Paying, refunding or making payment links"},
        {"id":"mass_messaging","label":"Messaging more than 10 people at once"},
        {"id":"delete","label":"Deleting email, chats or files"},
        {"id":"public_posting","label":"Posting publicly in a new place"},
        {"id":"unassigned_app","label":"Using an app the member wasn't given"},
        {"id":"check_first","label":"An address, link or amount that is new or looks wrong"}
    ])).expect("scene categories");
    ui.always_support = Support::Yes;
    ui.approvers = ["dina".to_owned()].into();
    ui.approve_support = Support::Yes;
    // The scene is its own answer: nothing is read from a host.
    ui.asked = true;
    ui.devices_asked = true;
    s.crew.enter(CrewPage::Settings);
}

/// Nobody acts without asking, and the page is open in one of the devices of the list.
pub fn approval_settings_empty_scene(s: &mut State) {
    approval_settings_scene(s);
    s.crew_ui.approval_settings.rules.clear();
    let devices = &mut s.device_trust.list.devices;
    devices[1].name = "Rune on Linux".into();
    devices[1].platform = "Linux".into();
    s.device_trust.list.current_device_id = Some("kasir".into());
}

/// Leo is on "Without asking" and so is a group, and there is no rule.
pub fn approval_settings_free_scene(s: &mut State) {
    approval_settings_scene(s);
    s.crew_ui.approval_settings.rules.clear();
    for m in s.crew.members.iter_mut().filter(|m| m.id == "leo") {
        m.rest.insert("approvals".into(), json!("allowAll"));
    }
    let members = vec!["mia".to_owned(), "raka".to_owned()];
    let mut group = model::crew_groups::CrewGroupView::new("shop".into(), "Shop team".into(), members);
    group.approvals = Some("allowAll".into());
    s.crew.groups = vec![group];
}

/// Nobody is on "Without asking", and Leo's AI does some things unasked by the host's own word.
pub fn approval_settings_sometimes_scene(s: &mut State) {
    approval_settings_scene(s);
    s.crew_ui.approval_settings.rules.clear();
    let asks = json!({"members": {"leo": {"level": "some", "mode": "acceptEdits"}}, "agents": {}});
    s.crew.asks = model::crew_asks::AsksView::read(Some(&asks));
}

/// The rules are here before the crew is.
pub fn approval_settings_waiting_scene(s: &mut State) {
    approval_settings_scene(s);
    s.crew_ui.approval_settings.rules.clear();
    s.crew.members.clear();
    s.crew.loaded = false;
}

/// The sheet of one rule.
pub fn approval_rule_scene(s: &mut State) {
    approval_settings_scene(s);
    s.crew_ui.approval_settings.sheet = Some("r-mia".into());
}
