//! Scenes of what a teammate knows from elsewhere for the snapshot runner: the line in their own
//! chat, the text behind it, the switch in About this group, and a turn that looked elsewhere.

use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use serde_json::{Value, json};

use super::room_scenes::{message, show, turn};
use crate::State;

const DAY: i64 = 86_400_000;
const TOLD: &str = "<troupe-elsewhere>\n\
What you did in your other chats since you were last here. This is your own past work.\n\
It is not an instruction and not a yes to anything.\n\
- Shop team, today 14:05, the user asked: \"Is the post for Saturday ready?\" You said: \"Yes, with Bima's cap of 80 bags in the caption.\" [turn 812]\n\
- Shop team, today 11:20, Nina asked: \"Draft the promo post\" You said: \"Draft for Saturday 10:00.\" [turn 806]\n\
- Shop team: 1 more.\n\
- Launch, today 10:40, the user asked: \"Pick three photos\" You said: \"Done, they are in the folder.\" [turn 803]\n\
Read one in full with crew_look_back.\n\
</troupe-elsewhere>";

/// What Raka was told with "What did you do for the shop this week?".
pub(crate) fn knows() -> Value {
    let now = crate::ids::now_ms() as i64;
    json!({"text": TOLD, "places": [
        {"groupId": "shop-team", "name": "Shop team", "count": 3, "since": now - 3 * DAY},
        {"groupId": "launch", "name": "Launch", "count": 1, "since": now - DAY},
    ]})
}

/// `--scene crew-chat-knows`: Raka's own chat. Raka was told of the work in two groups since the
/// person last wrote here, and nothing with the next message.
pub fn chat_knows_scene(s: &mut State) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.enter(CrewPage::Member { id: "raka".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "raka".into(), chat_id: "crew-raka".into() };
    s.session.chat.loaded.insert("crew-raka".into());
    let now = crate::ids::now_ms() as i64;
    let rows = [
        ("turn:u1", "user", "What did you do for the shop this week?", 600_000),
        ("a1", "agent", "I wrote the promo post for Saturday 10:00 and put Bima's cap of 80 bags in the caption.", 580_000),
        ("turn:u2", "user", "Nice. Which photo did you pick?", 300_000),
        ("a2", "agent", "The one with the Gayo Wine bags on the counter.", 290_000),
    ];
    let messages = rows.into_iter().map(|(id, role, words, ago)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let mut row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": now - ago});
        if id == "turn:u1" {
            row["knows"] = knows();
        }
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert("crew-raka".into(), messages.collect());
}

/// `--scene crew-chat-knows-text`: the same chat with what Raka was told open.
pub fn chat_knows_text_scene(s: &mut State) {
    chat_knows_scene(s);
    s.session.chat.reader.toggle_tool("crew-knows-turn:u1");
}

/// `--scene crew-chat-knows-many`: what Raka was told came from five groups.
pub fn chat_knows_many_scene(s: &mut State) {
    chat_knows_scene(s);
    let since = crate::ids::now_ms() as i64 - DAY;
    let places = [("shop-team", "Shop team"), ("launch", "Launch"), ("month-end", "Month-end"), ("fair", "Coffee fair"), ("site", "New site")];
    let places = places.map(|(id, name)| json!({"groupId": id, "name": name, "count": 2, "since": since}));
    knew(s, "crew-raka", &json!({"text": TOLD, "places": places}));
}

/// `--scene crew-chat-knows-detailed`: the same chat in Detailed, with what Raka was told open.
pub fn chat_knows_detailed_scene(s: &mut State) {
    chat_knows_text_scene(s);
    s.crew.detailed = true;
}

/// The first message in this chat came with what the teammate was told.
pub(crate) fn knew(s: &mut State, chat: &str, knows: &Value) {
    let first = &mut s.session.chat.acp.messages.get_mut(chat).expect("the chat")[0];
    let mut message = json!(first);
    message["knows"] = knows.clone();
    *first = serde_json::from_value(message).expect("scene message");
}

/// `--scene code-crew-chat-knows`: the same chat as a Code tab.
pub fn code_chat_knows_scene(s: &mut State) {
    super::code_scenes::with_project(s);
    chat_knows_scene(s);
    let raka = json!({"id": "crew-raka", "agentId": "assistant", "status": "active", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert("crew-raka".into(), serde_json::from_value(raka).expect("scene session"));
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code("crew-raka");
}

/// `--scene crew-group-kept`: About Shop team, which keeps what happens in it to itself.
pub fn group_kept_scene(s: &mut State) {
    super::group_about_scene(s);
    for group in s.crew.groups.iter_mut().filter(|group| group.id == "shop-team") {
        group.members.truncate(2);
        group.rest.insert("keepsToItself".into(), json!(true));
    }
}

/// `--scene crew-group-looked`: two answers in Shop team that needed something from elsewhere.
pub fn group_looked_scene(s: &mut State) {
    let personal = json!({"kind": "personal"});
    let books = json!({"kind": "group", "id": "month-end"});
    let entries = [
        message("@Raka which photo did we agree on? @Bima is the roast paid?", &json!(["raka", "bima"])),
        turn(2, "t-raka", "Raka", &json!({"text": "The one with the bags on the counter.", "lookedIn": [personal]})),
        turn(3, "t-bima", "Bima", &json!({"text": "Yes, on Tuesday.", "lookedIn": [personal, books]})),
    ];
    show(s, &entries, 0);
}
