//! Snapshot scenes of a teammate's work apart from the talk with the person: Bima's own chat with
//! one quiet line for each chat that has some, and those chats, open to read.

use model::crew::{CrewPage, MemberChat};
use serde_json::{Value, json};

use super::handoffs::Of;
use super::room_scenes::turn;
use super::routine_scenes::today;
use crate::State;

const OWN: &str = "crew-bima";
/// What others asked of Bima.
pub(super) const ASKED: &str = "bima-teammates";
/// What Bima began unasked.
pub(super) const IDEAS: &str = "bima-ideas";

/// What `from` asked of Bima, outside a group.
pub(super) fn asked(seq: i64, id: &str, from: &str, title: &str, fields: &Value) -> Value {
    let at = today(seq * 1000);
    let mut row = json!({
        "groupId": null, "requestId": format!("r-{id}"), "cause": "handoff", "hop": 1, "title": title, "ask": title,
        "fromTurnId": format!("own-{id}"), "fromChatTurnId": format!("turn-{id}"),
        "fromMemberId": from.to_lowercase(), "fromMemberName": from,
        "chatId": ASKED, "createdAt": at, "startedAt": at, "finishedAt": at + 500,
    });
    for (key, field) in fields.as_object().expect("fields") {
        row[key] = field.clone();
    }
    turn(seq, id, "Bima", &row)
}

/// What the crew handed to each other, as the host lists it.
pub(super) fn hand_offs(s: &mut State, rows: Vec<Value>) {
    let rows = rows.into_iter().rev().map(|row| serde_json::from_value(row).expect("scene turn")).collect();
    s.crew_ui.hand_offs.fill(Of::Everyone, rows);
    s.hand_offs_tick();
}

/// `chat` as it was read, at rest.
fn said(s: &mut State, chat: &str, words: &[(&str, &str, &str)]) {
    let messages = words.iter().enumerate().map(|(n, (id, role, words))| {
        let blocks = json!([{"type": "text", "text": words}]);
        let message = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": today(n as i64 * 1000)});
        serde_json::from_value(message).expect("scene message")
    });
    let acp = &mut s.session.chat.acp;
    acp.messages.insert(chat.into(), messages.collect());
    let session = json!({"id": chat, "agentId": "assistant", "status": "active", "title": null, "activeTurn": false});
    acp.sessions.insert(chat.into(), serde_json::from_value(session).expect("scene session"));
    s.session.chat.loaded.insert(chat.into());
}

/// The turns of these chats that are at work now.
pub(super) fn works(s: &mut State, chat: &str) {
    let session = json!({
        "id": chat, "agentId": "assistant", "status": "active", "title": null, "activeTurn": true, "openTurnId": "turn-1",
    });
    s.session.chat.acp.sessions.insert(chat.into(), serde_json::from_value(session).expect("scene session"));
    let activity = json!({"sessions": {chat: {"busy": true}}});
    s.rail.live.activity.replace(activity).expect("scene activity");
}

/// `--scene crew-apart`: Bima and the person talked about one thing. The rest is two lines.
pub fn apart_scene(s: &mut State) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    let mut members = json!(s.crew.members);
    let bima = members.as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "bima").expect("Bima");
    bima["chats"] = json!([
        {"chatId": OWN, "place": {"kind": "personal"}, "ended": false},
        {"chatId": ASKED, "place": {"kind": "teammates"}, "ended": false},
        {"chatId": IDEAS, "place": {"kind": "initiative"}, "ended": false},
    ]);
    s.crew.apply_watch(json!({"members": members, "groups": super::group_scenes::groups()})).expect("scene crew");
    s.crew.enter(CrewPage::Member { id: "bima".into() });
    s.crew.member_chat = MemberChat::Open { member_id: "bima".into(), chat_id: OWN.into() };
    said(s, OWN, &[
        ("u", "user", "How much did we spend on packaging in November?"),
        ("a", "agent", "Rp 1.840.000, most of it for the 200 g bags."),
    ]);
    said(s, ASKED, &[
        ("turn:crew-t-stock", "user", "From Nina\n\nCheck the Gayo stock\n\nHow many bags of Gayo Wine can we promise for the weekend?"),
        ("a1", "agent", "14 kg are roasted, so about 90 bags. I would promise 80."),
        ("turn:crew-t-invoice", "user", "From Nina\n\nIs invoice 0412 paid?\n\nToko Rasa asks for its receipt."),
        ("a2", "agent", "Yes, Toko Rasa paid it on Thursday."),
    ]);
    said(s, IDEAS, &[
        ("turn:idea-late-self", "user", "Idea · Find the late payments\n\nLook which invoices are past their date."),
        ("a3", "agent", "Two invoices are late: 0398 and 0405."),
    ]);
    hand_offs(s, vec![
        asked(1, "t-stock", "Nina", "Check the Gayo stock", &json!({})),
        asked(2, "t-invoice", "Nina", "Is invoice 0412 paid?", &json!({})),
    ]);
    let idea = json!({
        "id": "late", "memberId": "bima", "title": "Find the late payments", "text": "Look which invoices are past their date.",
        "createdAt": today(1000), "answeredAt": today(2000), "state": "started", "chatId": IDEAS, "byMember": true,
    });
    s.crew_initiative_watched(&json!({"members": [], "ideas": [idea]}));
}

/// `--scene crew-apart-waiting`: what Nina asked for waits for the person, and an idea goes on.
pub fn apart_waiting_scene(s: &mut State) {
    apart_scene(s);
    works(s, IDEAS);
    super::approval_scenes::supported(s);
    let request = super::approval_scenes::request(
        "perm-bima", "bima", ASKED, 3, "wants to send the receipt to Toko Rasa", "mcp__gmail__send_email", "gmail",
        Some("Here is the receipt for invoice 0412. Thank you!"), None,
    );
    s.crew_ui.approvals.apply(&json!({"requests": [request]})).expect("scene request");
}

/// `--scene crew-apart-open`: that request in the chat it is from, which is only to read.
pub fn apart_open_scene(s: &mut State) {
    apart_waiting_scene(s);
    s.open_chat_in_place(ASKED);
}

/// `--scene crew-apart-ideas`: Bima at work on an idea nobody asked for, with the way to stop it.
pub fn apart_ideas_scene(s: &mut State) {
    apart_scene(s);
    works(s, IDEAS);
    s.open_chat_in_place(IDEAS);
}

/// `--scene code-crew-apart`: the same lines under Bima's card in Code.
pub fn apart_code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, apart_scene);
    s.show_home_chat_in_code(OWN);
}

/// `--scene code-crew-apart-open`: what Nina asked for, open in Code.
pub fn apart_open_code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, apart_waiting_scene);
    s.show_home_chat_in_code(OWN);
    s.open_chat_in_place(ASKED);
}
