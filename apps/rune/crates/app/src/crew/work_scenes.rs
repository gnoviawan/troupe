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
        ("sheet", "Sheets · read Stok!A1:F40", 0.5),
        ("photo", "Files · find the Gayo Wine photo", 1.5),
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
            "From Nina · Shop team\n\nWrite the Instagram post\n\nFor the weekend promo, with a photo of the Gayo Wine.",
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

/// `--scene crew-work-waiting`: the same chat while it waits for the user.
pub fn work_waiting_scene(s: &mut State) {
    asking(s);
    s.open_work(CHAT, Some(TURN));
}

/// Raka's chat brought the request itself, with the call and the AI's own answers. `asking` first.
pub(super) fn brought(s: &mut State) {
    let entry = s
        .crew_ui
        .approvals
        .get("perm-raka")
        .expect("the request");
    let options = entry
        .options
        .iter()
        .map(|o| json!({"optionId": o.option_id, "name": o.name, "kind": o.kind}));
    let prompt = json!({
        "requestId": "perm-raka", "agentId": "assistant", "sessionId": CHAT,
        "options": options.collect::<Vec<_>>(),
        "toolCall": {"toolCallId": "call-perm-raka", "title": entry.title, "rawInput": {"caption": entry.draft}}
    });
    let prompt = serde_json::from_value(prompt).expect("scene permission");
    let prompts = &mut s.session.chat.acp.pending_permissions;
    prompts.insert("perm-raka".into(), prompt);
}

/// `--scene crew-work-asked`: the same card when the chat brought the request itself. Its own
/// prompt, with the AI's "Always allow", does not stand there.
pub fn work_asked_scene(s: &mut State) {
    work_waiting_scene(s);
    brought(s);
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

/// `--scene crew-work-passed`: the same chat after Raka read one more message of the group, for which
/// he had nothing to add.
pub fn work_passed_scene(s: &mut State) {
    work_scene(s);
    let blocks = |words: &str| json!([{"type": "text", "text": words}]);
    let heard = "Group · Shop team\n\nDid the courier bring the new lids?";
    let more = [
        json!({"id": "turn:crew-t-lids", "role": "user", "blocks": blocks(heard), "streaming": false, "timestamp": 10.0}),
        json!({"id": "lids", "role": "agent", "blocks": blocks("<pass/>"), "streaming": false, "timestamp": 11.0}),
    ];
    let messages = s.session.chat.acp.messages.get_mut(CHAT).expect("the chat");
    messages.extend(more.map(|message| serde_json::from_value(message).expect("scene message")));
}

/// `--scene code-crew-work-passed`.
pub fn code_work_passed_scene(s: &mut State) {
    super::code_scenes::group_tab(s, work_passed_scene);
    s.open_work(CHAT, Some(TURN));
}

/// `--scene code-crew-work`: the chat over the group's tab in Code.
pub fn code_work_scene(s: &mut State) {
    super::code_scenes::group_tab(s, asking);
    s.open_work(CHAT, Some(TURN));
}
