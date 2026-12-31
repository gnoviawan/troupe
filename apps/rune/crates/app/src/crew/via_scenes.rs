//! Scenes of what the person wrote or answered in Telegram, for the snapshot runner: in a
//! teammate's own chat, in a group, in the same chat as a Code tab, and on an approval card.

use model::crew::{CrewPage, MemberChat, WorkspaceMode};
use serde_json::{Value, json};

use super::room_scenes::{message, show, turn};
use crate::State;

/// What the host makes of a message forwarded to the teammate's contact and one typed after it.
pub(crate) const FORWARDED: &str = "> Forwarded from Rudi:\n\
> Stock this morning:\n\
> Gayo Wine 14 kg\n\
> Toraja 6 kg\n\
> Java Preanger is out until Thursday, the truck broke down on the way from Bandung\n\n\
Put only what we have in the post.";

pub(super) fn chat(s: &mut State, rows: &[(&str, &str, &str, bool)]) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.enter(CrewPage::Member { id: "raka".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "raka".into(), chat_id: "crew-raka".into() };
    s.session.chat.loaded.insert("crew-raka".into());
    let began = super::routine_scenes::earlier_today(15 * 60_000);
    let messages = rows.iter().zip(1..).map(|((id, role, words, from_phone), n)| {
        let blocks = json!([{"type": "text", "text": words}]);
        let mut row = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": began + n * 60_000});
        if *from_phone {
            row["via"] = json!("telegram");
        }
        serde_json::from_value(row).expect("scene message")
    });
    s.session.chat.acp.messages.insert("crew-raka".into(), messages.collect());
}

/// `--scene crew-chat-via`: one message written here, then two from the market, the first with
/// what Rudi wrote in it.
pub fn chat_via_scene(s: &mut State) {
    chat(s, &[
        ("turn:u1", "user", "Which photo goes with the Saturday post?", false),
        ("a1", "agent", "The one with the Gayo Wine bags on the counter.", false),
        ("turn:u2", "user", FORWARDED, true),
        ("a2", "agent", "Done. The post has Gayo Wine and Toraja, and says that Java Preanger is back on Thursday.", false),
        ("turn:u3", "user", "Good. Post it at ten.", true),
        ("a3", "agent", "It goes out on Saturday at 10:00.", false),
    ]);
}

pub fn chat_via_light_scene(s: &mut State) {
    chat_via_scene(s);
    s.dark = false;
}

/// `--scene code-crew-chat-via`: the same chat as a Code tab.
pub fn code_chat_via_scene(s: &mut State) {
    chat_tab(s, chat_via_scene);
}

/// Raka's chat as `scene` has it, in a Code tab.
pub(super) fn chat_tab(s: &mut State, scene: fn(&mut State)) {
    super::code_scenes::with_project(s);
    scene(s);
    let raka = json!({"id": "crew-raka", "agentId": "assistant", "status": "active", "title": null, "activeTurn": false});
    s.session.chat.acp.sessions.insert("crew-raka".into(), serde_json::from_value(raka).expect("scene session"));
    s.crew.mode = WorkspaceMode::Code;
    s.crew_ui.place_loaded = true;
    s.show_home_chat_in_code("crew-raka");
}

pub fn code_chat_via_light_scene(s: &mut State) {
    code_chat_via_scene(s);
    s.dark = false;
}

/// A message to Shop team after the first one, `seq` in the order of the page.
fn later(seq: i64, id: &str, text: &str, mentions: &Value) -> Value {
    let mut message = message(text, mentions);
    let at = message["at"].as_i64().expect("scene time") + (seq - 2) * 60_000;
    message["id"] = json!(id);
    message["seq"] = json!(seq);
    message["rev"] = json!(seq);
    message["at"] = json!(at);
    message["via"] = json!("telegram");
    message
}

/// `--scene crew-group-via`: a group the person writes in from both places.
pub fn group_via_scene(s: &mut State) {
    let words = FORWARDED.replace("Put only", "@Raka put only");
    let entries = [
        message("@Raka which photo goes with the Saturday post?", &json!(["raka"])),
        turn(2, "t-photo", "Raka", &json!({"text": "The one with the Gayo Wine bags on the counter."})),
        later(3, "m2", &words, &json!(["raka"])),
        turn(4, "t-post", "Raka", &json!({"requestId": "m2", "text": "Done. The post has Gayo Wine and Toraja."})),
        later(5, "m3", "@Mia tell the regulars at ten.", &json!(["mia"])),
        turn(6, "t-regulars", "Mia", &json!({"requestId": "m3", "text": "46 messages are ready for ten."})),
    ];
    show(s, &entries, 0);
}

pub fn group_via_light_scene(s: &mut State) {
    group_via_scene(s);
    s.dark = false;
}

/// `--scene crew-approval-answered-there`: Mia's mail was allowed with the button in Telegram.
pub fn approval_answered_there_scene(s: &mut State) {
    super::approval_scenes::chat_scene(s);
    let title = "Send the reply to Pak Budi";
    let mut entry = super::approval_scenes::request("perm-mia", "mia", "crew-mia", 1, title, "mcp__gmail__send_reply", "gmail", None, None);
    entry["state"] = json!("answered");
    entry["answer"] = json!({
        "optionId": "allow", "at": crate::ids::now_ms() as i64, "deviceId": "messenger:telegram", "deviceName": "Telegram", "edited": false,
    });
    s.session.chat.acp.pending_permissions.remove("perm-mia");
    s.rail.live.activity.replace(json!({"sessions": {}})).expect("scene activity");
    s.crew_requests_watched(&json!({"requests": [entry]}));
}

pub fn approval_answered_there_light_scene(s: &mut State) {
    approval_answered_there_scene(s);
    s.dark = false;
}
