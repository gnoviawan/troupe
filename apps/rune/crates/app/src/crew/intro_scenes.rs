//! Snapshot scenes for hiring, a member's first chat and the crew's first day.

use model::crew::{CrewPage, MemberChat};
use serde_json::{Value, json};
use ui::composer::Attachment;

use super::scenes::{hire_scene, members_scene};
use crate::State;
use crate::composer::Host;
use crate::ids::now_ms;

const MINUTE: f64 = 60_000.0;

fn hosts_apps(s: &mut State, apps: Value) {
    let acp = &mut s.session.chat.acp;
    acp.mcp_servers = serde_json::from_value(apps).expect("scene apps");
    acp.mcp_servers_loaded = true;
    acp.mcp_read_pending = false;
}

/// `--scene crew-hire-apps`: one app needs a sign-in, one is connected and picked.
pub fn hire_apps_scene(s: &mut State) {
    hire_scene(s);
    hosts_apps(s, json!([
        {"id": "instagram", "name": "Instagram", "type": "http", "url": "https://example.com/instagram", "enabled": true},
        {"id": "drive", "name": "Google Drive", "type": "http", "url": "https://example.com/drive", "enabled": true}
    ]));
    let status = &mut s.session.chat.acp.mcp_probe_status;
    status.insert("instagram".into(), json!("authRequired"));
    status.insert("drive".into(), json!("connected"));
    if let Some(e) = &mut s.crew_ui.editor {
        e.apps = vec!["drive".into()];
    }
}

/// `--scene crew-hire-no-apps`.
pub fn hire_no_apps_scene(s: &mut State) {
    hire_scene(s);
    hosts_apps(s, json!([]));
}

/// `--scene crew-hire-no-agent`: nothing is installed for a teammate to run on.
pub fn hire_no_agent_scene(s: &mut State) {
    members_scene(s);
    s.session.composer.agents.clear();
    s.edit_crew_member(None);
    s.crew_job("Researcher");
    hosts_apps(s, json!([]));
}

/// `--scene crew-first-chat`: Sari was hired five minutes ago and waits on her one question.
pub fn first_chat_scene(s: &mut State) {
    first_chat(s);
    let hired = now_ms() - 5.0 * MINUTE;
    let wrote = json!({"sessionId": "crew-sari", "title": "Sari", "kind": "crew", "createdAt": hired, "lastActivityAt": hired + 4_000.0});
    s.session.chats.list_mut().push(serde_json::from_value(wrote).expect("scene chat"));
}

/// Sari's first chat before the list of chats has heard of it.
pub(super) fn first_chat(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    let hired = now_ms() - 5.0 * MINUTE;
    s.crew
        .apply_watch(json!({"members": [
            {"id": "sari", "name": "Sari", "avatar": "face2:1.3.0.0.4", "title": "Writer",
             "brain": {"agentId": "assistant"}, "chatId": "crew-sari", "createdAt": hired as u64},
            {"id": "leo", "name": "Leo", "avatar": "leo", "title": "Inbox",
             "brain": {"agentId": "assistant"}, "createdAt": hired as u64}
        ]}))
        .expect("scene crew");
    s.crew.enter(CrewPage::Member { id: "sari".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "sari".into(), chat_id: "crew-sari".into() };
    let chat = &mut s.session.chat;
    chat.loaded.insert("crew-sari".into());
    let session = json!({
        "id": "crew-sari", "agentId": "assistant", "status": "active", "title": null,
        "activeTurn": true, "openTurnId": "turn-1"
    });
    chat.acp.sessions.insert("crew-sari".into(), serde_json::from_value(session).expect("scene session"));
    let messages = json!([
        {"id": "turn:hired", "role": "user", "streaming": false, "timestamp": hired,
         "blocks": [{"type": "text", "text": model::crew_intro::marker("Writer")}]},
        {"id": "hello", "role": "agent", "streaming": false, "timestamp": hired + 4_000.0,
         "blocks": [{"type": "text", "text": "Hi, I'm Sari. I write your captions, product pages and the newsletter."}]}
    ]);
    chat.acp.messages.insert("crew-sari".into(), serde_json::from_value(messages).expect("scene messages"));
    let question = json!({
        "questionId": "q-sari", "agentId": "assistant", "sessionId": "crew-sari",
        "question": "What should I write first?",
        "options": [
            {"value": "caption", "label": "A caption for the next post"},
            {"value": "page", "label": "A product page"},
            {"value": "newsletter", "label": "This week's newsletter"}
        ],
        "allowFreeText": true
    });
    chat.acp
        .pending_questions
        .insert("q-sari".into(), serde_json::from_value(question).expect("scene question"));
    s.rail
        .live
        .activity
        .replace(json!({"sessions": {"crew-sari": {"busy": true, "needsYou": true}}}))
        .expect("scene activity");
}

/// `--scene crew-today-ideas`: the longest idea beside a longer name, for a narrow phone.
pub fn today_ideas_scene(s: &mut State) {
    today_first_day_scene(s);
    if let Some(member) = s.crew.members.iter_mut().find(|m| m.id == "leo") {
        member.name = "Sekar Ayu".into();
        member.job = "Scheduling".into();
    }
}

/// `--scene crew-today-hello`: ten people hired in one go, a long name and a long job among them.
pub fn today_hello_scene(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    let hired = (now_ms() - 30.0 * MINUTE) as u64;
    let people = [
        ("crew-master", "Crew Master", "Chief of staff"),
        ("leo", "Leo", "Inbox"),
        ("maha", "Maharani Kusumawardhani", "Bookings, reminders and the calendar of both shops"),
        ("raka", "Raka", "Instagram"),
        ("bima", "Bima", "Bookkeeping"),
        ("mia", "Mia", "Customer chat"),
        ("sari", "Sari", "Writer"),
        ("dodi", "Dodi", "Orders"),
        ("tara", "Tara", "Designer"),
        ("edo", "Edo", "Researcher"),
    ];
    let members: Vec<Value> = people
        .iter()
        .enumerate()
        .map(|(n, (id, name, job))| {
            let face = format!("face2:{}.{}.0.1.{}", n % 5, n % 3, n % 5);
            json!({"id": id, "name": name, "avatar": face, "title": job, "createdAt": hired})
        })
        .collect();
    s.crew.apply_watch(json!({ "members": members })).expect("scene crew");
    super::today_scenes::an_empty_day(s);
}

/// `--scene crew-today-ask`: who gets the words, picked under the field.
pub fn today_ask_scene(s: &mut State) {
    today_hello_scene(s);
    s.crew_ui.intro.ask = rune::TextEdit::new("Ask the couriers why the Bandung orders are late");
    s.overlays.open(super::intro::ASK_MENU);
}

/// `--scene crew-today-ask-files`: two files wait to go with the words.
pub fn today_ask_files_scene(s: &mut State) {
    today_hello_scene(s);
    s.crew_ui.intro.ask = rune::TextEdit::new("Check these two against each other");
    let sheet = |n: usize, name: &str| Attachment::FileEmbed {
        id: format!("scene-{n}"),
        name: name.into(),
        mime_type: "text/csv".into(),
        text: "Item,Kg\nGayo,12\n".into(),
        size: 16,
    };
    s.restage(&Host::Today, vec![sheet(1, "orders-this-week.csv"), sheet(2, "stock-count.csv")]);
}

/// `--scene crew-today-ask-drop`: a file is held over the box.
pub fn today_ask_drop_scene(s: &mut State) {
    today_ask_files_scene(s);
    s.draft_mut(&Host::Today).drop_active = true;
}

/// `--scene crew-today-first-day`: everyone is new, one already asks something.
pub fn today_first_day_scene(s: &mut State) {
    super::shell_scene(s);
    s.layout.record.rail_width = 248.0;
    let hired = (now_ms() - 30.0 * MINUTE) as u64;
    s.crew
        .apply_watch(json!({"members": [
            {"id": "crew-master", "name": "Crew Master", "avatar": "face2:0.0.1.1.1", "title": "Chief of staff", "createdAt": hired},
            {"id": "leo", "name": "Leo", "avatar": "leo", "title": "Inbox", "chatId": "crew-leo", "createdAt": hired},
            {"id": "raka", "name": "Raka", "avatar": "face2:2.1.0.1.3", "title": "Instagram", "createdAt": hired},
            {"id": "bima", "name": "Bima", "avatar": "face2:3.2.1.0.2", "title": "Bookkeeping", "createdAt": hired}
        ]}))
        .expect("scene crew");
    super::today_scenes::an_empty_day(s);
    s.rail
        .live
        .activity
        .replace(json!({"sessions": {"crew-leo": {"busy": true, "needsYou": true}}}))
        .expect("scene activity");
}
