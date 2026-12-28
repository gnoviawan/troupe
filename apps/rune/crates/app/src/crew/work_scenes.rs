//! Snapshot scenes of a teammate's work in a group: the chat behind Raka's turn in Shop team.

use serde_json::{json, Value};

use super::room_scenes::{promo, show};
use crate::State;

/// Raka's chat for Shop team.
const CHAT: &str = "shop-raka";
const TURN: &str = "t-raka";

/// Shop team, whose turn of Raka ran in the chat he has for the group. `raka` says how that turn
/// stands.
fn shop(s: &mut State, raka: &Value, running: u32) {
    let mut raka = raka.clone();
    raka["chatId"] = json!(CHAT);
    show(s, &promo(&raka), running);
    let mut members = json!(s.crew.members);
    let raka = members
        .as_array_mut()
        .expect("members")
        .iter_mut()
        .find(|m| m["id"] == "raka")
        .expect("Raka");
    raka["chats"] = json!([
        {"chatId": "crew-raka", "place": {"kind": "personal"}, "ended": false},
        {"chatId": CHAT, "place": {"kind": "group", "id": "shop-team"}, "ended": false},
    ]);
    let groups = super::group_scenes::groups();
    s.crew
        .apply_watch(json!({"members": members, "groups": groups}))
        .expect("scene crew");
    said(s);
}

/// What the chat has so far.
fn said(s: &mut State) {
    let acp = &mut s.session.chat.acp;
    let tools = [
        ("sheet", "Sheets · read Stok!A1:F40", 1.5),
        ("photo", "Files · find the Gayo Wine photo", 2.5),
    ];
    let tools = tools.into_iter().map(|(id, title, at)| {
        let tool =
            json!({"toolCallId": id, "title": title, "status": "completed", "timestamp": at});
        serde_json::from_value(tool).expect("scene tool")
    });
    acp.tool_calls.insert(CHAT.into(), tools.collect());
    let words = [
        (
            "turn:crew-t-raka",
            "user",
            "Nina asks: write the Instagram post for the weekend promo.",
        ),
        (
            "t",
            "thought",
            "The cap is 80 bags. The price after 20% is Rp 116.000.",
        ),
        (
            "a",
            "agent",
            "I have the photo and Bima's cap. The post goes out on Saturday at 10:00.",
        ),
    ];
    let messages = words.into_iter().enumerate().map(|(n, (id, role, words))| {
        let blocks = json!([{"type": "text", "text": words}]);
        let message = json!({"id": id, "role": role, "blocks": blocks, "streaming": false, "timestamp": n as f64});
        serde_json::from_value(message).expect("scene message")
    });
    acp.messages.insert(CHAT.into(), messages.collect());
    s.session.chat.loaded.insert(CHAT.into());
}

/// `--scene crew-work`: the whole chat behind a turn that is done, with the way back.
pub fn work_scene(s: &mut State) {
    shop(
        s,
        &json!({"text": "Draft for Saturday 10:00, with Bima's cap in the caption."}),
        1,
    );
    s.open_work(CHAT, Some(TURN));
}

/// Raka asks to post, from the group's chat.
pub(super) fn asking(s: &mut State) {
    shop(s, &json!({"state": "running", "finishedAt": null}), 2);
    super::approval_scenes::supported(s);
    let post = "Sabtu ini aja: Gayo Wine diskon 20%. Cuma 80 bag, siapa cepat dia dapat.";
    let title = "wants to post the weekend promo on Instagram";
    let (tool, always) = ("mcp__instagram__publish_post", Some("public_posting"));
    let mut request = super::approval_scenes::request(
        "perm-raka",
        "raka",
        CHAT,
        3,
        title,
        tool,
        "instagram",
        Some(post),
        always,
    );
    request["turnId"] = json!("crew-t-raka");
    s.crew_ui
        .approvals
        .apply(&json!({"requests": [request]}))
        .expect("scene request");
}

/// `--scene crew-work-waiting`: the same chat while it waits for the user. The card is all that
/// stands under it.
pub fn work_waiting_scene(s: &mut State) {
    asking(s);
    s.open_work(CHAT, Some(TURN));
}

/// Raka's chat waits, and no turn on the page says for what.
pub(super) fn waiting(s: &mut State) {
    shop(s, &json!({"state": "stopped"}), 1);
    let activity = json!({"sessions": {CHAT: {"busy": true, "needsYou": true}}});
    s.rail
        .live
        .activity
        .replace(activity)
        .expect("scene activity");
}

/// `--scene crew-group-stray`: a question in a teammate's chat that no turn of the group shows.
pub fn group_stray_scene(s: &mut State) {
    waiting(s);
}

/// `--scene code-crew-work`: the chat over the group's tab in Code.
pub fn code_work_scene(s: &mut State) {
    super::code_scenes::group_tab(s, asking);
    s.open_work(CHAT, Some(TURN));
}
