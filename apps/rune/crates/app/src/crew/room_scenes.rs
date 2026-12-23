//! Group conversation scenes for the snapshot runner.

use model::crew::CrewPage;
use serde_json::{Value, json};

use super::rooms::RoomCall;
use crate::State;

/// 2026-12-19 10:02 UTC, when the shown conversations begin.
const START: i64 = 1_797_674_520_000;
const PROMO: &str = "@Nina weekend promo: 20% off Gayo Wine on Saturday. Post it, tell the regulars on WhatsApp, and check we have enough beans.";
const STOCK: &str = "14 kg of Gayo Wine roasted. That's about 90 bags of 150 g, so I'd cap the promo at 80. @Raka use 80 in the post, please.";

fn at(minutes: i64) -> i64 {
    START + minutes * 60_000
}

fn with(mut value: Value, fields: &Value) -> Value {
    for (key, field) in fields.as_object().expect("fields") {
        value[key] = field.clone();
    }
    value
}

fn message(text: &str, mentions: &Value) -> Value {
    json!({"kind": "message", "id": "m1", "seq": 1, "rev": 1, "groupId": "shop-team", "at": at(0), "text": text, "mentions": mentions})
}

/// A finished turn that answers the message; `fields` say what is different.
fn turn(seq: i64, id: &str, name: &str, fields: &Value) -> Value {
    let member = name.to_lowercase();
    let turn = json!({
        "kind": "turn", "id": id, "seq": seq, "rev": seq, "groupId": "shop-team", "requestId": "m1",
        "memberId": member, "memberName": name, "cause": "message", "hop": 0, "hopCap": 3, "state": "done",
        "chatId": format!("crew-{member}"), "chatTurnId": format!("crew-{id}"),
        "createdAt": at(seq - 2), "startedAt": at(seq - 2), "finishedAt": at(seq - 2) + 41_000,
    });
    with(turn, fields)
}

/// What `from`, a (turn id, name), asked of `name`.
fn asked(seq: i64, id: &str, from: (&str, &str), name: &str, title: &str, fields: &Value) -> Value {
    let hand_off = json!({
        "cause": "handoff", "hop": 1, "fromTurnId": from.0, "fromMemberId": from.1.to_lowercase(), "fromMemberName": from.1,
        "title": title, "ask": title,
    });
    turn(seq, id, name, &with(hand_off, fields))
}

/// Shop team's page with these entries.
fn show(s: &mut State, entries: &[Value], running: u32) {
    super::group_scenes::crew(s, super::group_scenes::groups());
    s.crew.open_page(CrewPage::Group { id: "shop-team".into() });
    s.crew_rooms_activity(&json!({"groups": [{"groupId": "shop-team", "running": running, "lastAt": at(8)}], "handoffsRev": 1}));
    s.crew_room_watched("group:shop-team", &json!({"groupId": "shop-team", "entries": entries, "hasMore": false}), false);
}

fn steps(s: &mut State, turn: &str, steps: &Value) {
    let call = RoomCall::Steps { group: "shop-team".into(), turn: turn.into(), open: false };
    s.crew_room_reply(call, 0, Ok(Some(json!({"steps": steps}))));
}

/// One request of Raka's, made in his group turn.
fn requested(s: &mut State) {
    super::approval_scenes::supported(s);
    let post = "Sabtu ini aja: Gayo Wine diskon 20%. Fruity, winey, roasted Kamis kemarin. Cuma 80 bag, siapa cepat dia dapat. Order lewat link di bio.";
    let title = "wants to post the weekend promo on Instagram";
    let request =
        super::approval_scenes::request("perm-raka", "raka", "crew-raka", 3, title, "mcp__instagram__publish_post", "instagram", Some(post), None);
    let request = with(request, &json!({"turnId": "crew-t-raka"}));
    s.crew_ui.approvals.apply(&json!({"requests": [request]})).expect("scene request");
}

/// Nina splits the promo three ways: Bima is done, Raka works, Mia works.
fn promo(raka: &Value) -> Vec<Value> {
    let nina = ("t-nina", "Nina");
    vec![
        message(PROMO, &json!(["nina"])),
        turn(2, "t-nina", "Nina", &json!({"text": "On it. I split it three ways:"})),
        asked(3, "t-bima", nina, "Bima", "Bima checks Gayo stock", &json!({"text": STOCK})),
        asked(4, "t-raka", nina, "Raka", "Raka writes the Instagram post", raka),
        asked(5, "t-mia", nina, "Mia", "Mia messages 46 regulars on WhatsApp", &json!({"state": "running", "finishedAt": null})),
    ]
}

/// `--scene crew-group`: Simple, with who does what under the lead's words.
pub fn group_chat_scene(s: &mut State) {
    let raka = json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption."});
    show(s, &promo(&raka), 1);
}

/// `--scene crew-group-phone`: the same conversation, for a narrow window.
pub fn group_chat_phone_scene(s: &mut State) {
    group_chat_scene(s);
}

/// `--scene crew-group-detailed`: agents, tools, hand-offs and one the host refused.
pub fn group_detailed_scene(s: &mut State) {
    let mut entries = promo(&json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption.", "finishedAt": at(4)}));
    entries.push(asked(6, "t-leo", ("t-mia", "Mia"), "Leo", "Send me the customer list", &json!({
        "state": "refused", "reason": "not_in_group", "startedAt": null, "finishedAt": at(4), "hop": 2,
    })));
    show(s, &entries, 1);
    s.crew.detailed = true;
    steps(s, "t-nina", &json!([{"id": "s1", "title": "Skill · Plan a promo", "kind": "read", "status": "completed", "startedAt": at(0), "finishedAt": at(0) + 900}]));
    steps(s, "t-bima", &json!([{"id": "s2", "title": "Sheets · read Stok!A1:F40", "kind": "read", "status": "completed", "startedAt": at(1), "finishedAt": at(1) + 900}]));
    steps(s, "t-mia", &json!([{"id": "s3", "title": "WhatsApp · draft broadcast to label Regulars", "kind": "other", "status": "in_progress", "startedAt": at(3)}]));
}

/// `--scene crew-group-mention`: the @ menu over a half-written message.
pub fn group_mention_scene(s: &mut State) {
    group_chat_scene(s);
    s.crew_ui.rooms.group_mut("shop-team").draft.insert("@");
}

/// `--scene crew-group-limit`: three hand-offs in a circle, then the lead asks the person.
pub fn group_limit_scene(s: &mut State) {
    let entries = [
        message("Mia, tell the regulars about the Gayo Wine promo.", &json!(["mia"])),
        turn(2, "t-mia", "Mia", &json!({"text": "@Raka what's the final price after 20%?"})),
        asked(3, "t-raka", ("t-mia", "Mia"), "Raka", "What is the final price?", &json!({})),
        asked(4, "t-bima", ("t-raka", "Raka"), "Bima", "What does the sheet say?", &json!({"hop": 2})),
        asked(5, "t-raka-2", ("t-bima", "Bima"), "Raka", "Which price did you post?", &json!({"hop": 3})),
        turn(6, "t-cap", "Nina", &json!({
            "cause": "cap", "canContinue": true, "state": "running", "finishedAt": null,
            "text": "I stopped them after 3 hand-offs. They kept passing the price around: Raka's post says **Rp 116.000**, Bima's sheet says Gayo Wine is **Rp 125.000**.",
            "question": {
                "questionId": "q1", "agentId": "assistant", "text": "Which price is right for 150 g?", "multiSelect": false, "allowFreeText": false,
                "options": [{"label": "Rp 145.000, so Rp 116.000 on promo"}, {"label": "Rp 125.000, so Rp 100.000 on promo"}],
            },
        })),
    ];
    show(s, &entries, 1);
}

/// `--scene crew-group-limit-phone`: the same limit, for a narrow window.
pub fn group_limit_phone_scene(s: &mut State) {
    group_limit_scene(s);
}

/// `--scene crew-group-approval`: Raka's request sits in his turn.
pub fn group_approval_scene(s: &mut State) {
    let raka = json!({"state": "running", "finishedAt": null, "text": "Draft for Saturday 10:00, with Bima's cap in the caption."});
    show(s, &promo(&raka), 2);
    requested(s);
}

/// `--scene crew-group-waiting`: one member writes, the next waits for his turn.
pub fn group_waiting_scene(s: &mut State) {
    let queued = json!({"state": "queued", "waiting": "busy", "startedAt": null, "finishedAt": null});
    let entries = [
        message("@Nina plan the week. @Raka draft one post.", &json!(["nina", "raka"])),
        turn(2, "t-nina", "Nina", &json!({"state": "running", "finishedAt": null})),
        turn(3, "t-raka", "Raka", &queued),
    ];
    show(s, &entries, 1);
}

/// `--scene crew-group-failed`: the host stopped in the middle, and one more reason.
pub fn group_failed_scene(s: &mut State) {
    let entries = [
        message("@Raka draft one post. @Mia answer the open chats.", &json!(["raka", "mia"])),
        turn(2, "t-raka", "Raka", &json!({"state": "failed", "reason": "host_stopped"})),
        turn(3, "t-mia", "Mia", &json!({"state": "stopped", "text": "I answered two of five."})),
    ];
    show(s, &entries, 0);
}

/// `--scene crew-group-empty`: nobody has written yet.
pub fn group_empty_scene(s: &mut State) {
    show(s, &[], 0);
}

/// `--scene crew-group-unsupported`: a host without group conversations.
pub fn group_unsupported_scene(s: &mut State) {
    show(s, &[], 0);
    // It answers a watch it does not know with the crew.
    s.crew_room_watched("group:shop-team", &json!({"members": [], "groups": []}), false);
}
