//! Snapshot scenes of a teammate's work apart from the talk with the person: Bima's own chat with
//! one row for the chats that have some, and those chats, open to read.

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
/// What others asked of Bima before Bima got another AI.
pub(super) const BEFORE: &str = "bima-teammates-before";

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

/// Bima's chats apart, as the host lists them: the id, what each is for, and whether it is over.
pub(super) fn chats(s: &mut State, apart: &[(&str, &str, bool)]) {
    let own = json!({"chatId": OWN, "place": {"kind": "personal"}, "ended": false});
    let apart = apart.iter().map(|(id, kind, ended)| json!({"chatId": id, "place": {"kind": kind}, "ended": ended}));
    let mut members = json!(s.crew.members);
    let bima = members.as_array_mut().expect("members").iter_mut().find(|m| m["id"] == "bima").expect("Bima");
    bima["chats"] = std::iter::once(own).chain(apart).collect();
    s.crew.apply_watch(json!({"members": members, "groups": super::group_scenes::groups()})).expect("scene crew");
}

/// `--scene crew-apart`: Bima and the person talked about one thing. The rest is one row.
pub fn apart_scene(s: &mut State) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    chats(s, &[(ASKED, "teammates", false), (IDEAS, "initiative", false)]);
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

/// `--scene crew-apart-asks`: the same request, while the turn that made it is still open.
pub fn apart_asks_scene(s: &mut State) {
    apart_waiting_scene(s);
    works(s, ASKED);
    s.open_chat_in_place(ASKED);
}

/// `--scene code-crew-apart-asks`: the same in Code.
pub fn apart_asks_code_scene(s: &mut State) {
    super::code_tab_scenes::in_code(s, apart_waiting_scene);
    works(s, ASKED);
    s.show_home_chat_in_code(OWN);
    s.open_chat_in_place(ASKED);
}

/// `--scene crew-apart-earlier`: Bima thinks with another AI now, so the work for teammates goes on
/// in a new chat, which leads to the old one.
pub fn apart_earlier_scene(s: &mut State) {
    apart_scene(s);
    chats(s, &[(BEFORE, "teammates", true), (ASKED, "teammates", false), (IDEAS, "initiative", false)]);
    said(s, BEFORE, &[
        ("turn:crew-t-price", "user", "From Raka\n\nWhat does a bag of Gayo Wine cost us?"),
        ("a0", "agent", "Rp 61.000, with the bag and the label."),
    ]);
    s.open_chat_in_place(ASKED);
}

/// `--scene crew-apart-left`: Bima was let go. What Nina asked for can still be read.
pub fn apart_left_scene(s: &mut State) {
    apart_scene(s);
    let mut members = json!(s.crew.members);
    members.as_array_mut().expect("members").retain(|m| m["id"] != "bima");
    let left = json!([{"chatId": ASKED, "memberId": "bima", "home": null, "place": {"kind": "teammates"}, "name": "Bima"}]);
    let view = json!({"members": members, "groups": super::group_scenes::groups(), "retainedChats": left});
    s.crew.apply_watch(view).expect("scene crew");
    s.crew.enter(CrewPage::Activity);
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
